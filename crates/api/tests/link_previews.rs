mod common;

use althing_api::links;
use axum::{
    Router,
    http::{Method, StatusCode, header},
    routing::get,
};
use common::{TestApp, sample_png};
use serde_json::json;

/// A site with an Open Graph page and its image.
async fn site() -> String {
    let png = sample_png(1200, 630);
    let app = Router::new()
        .route(
            "/article",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    r#"<html><head>
                        <title>Fallback</title>
                        <meta property="og:title" content="Rust &amp; SQLite">
                        <meta property="og:description" content="A write-up.">
                        <meta property="og:site_name" content="Example Blog">
                        <meta property="og:image" content="/card.png">
                    </head><body></body></html>"#,
                )
            }),
        )
        .route(
            "/bare",
            get(|| async { ([(header::CONTENT_TYPE, "text/html")], "<p>no head</p>") }),
        )
        .route(
            "/card.png",
            get(move || {
                let png = png.clone();
                async move { ([(header::CONTENT_TYPE, "image/png")], png) }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

#[tokio::test]
async fn posts_with_links_get_a_preview_card() {
    let base = site().await;
    let app = TestApp::new().await;
    let cookie = app.signup("writer").await;

    let link = format!("{base}/article");
    let response = app
        .json(
            Method::POST,
            "/api/v1/posts",
            Some(&cookie),
            Some(json!({ "posts": [{ "body": format!("New post: {link}.") }] })),
        )
        .await;
    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "{:?}",
        response.json()
    );
    let id = response.json()["posts"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    // Not fetched yet: the post is published without waiting for the site.
    assert!(response.json()["posts"][0]["link_preview"].is_null());

    assert_eq!(
        links::process_pending(&app.state).await.expect("process"),
        1
    );
    // Nothing left to do.
    assert_eq!(
        links::process_pending(&app.state).await.expect("process"),
        0
    );

    let thread = app
        .get(&format!("/api/v1/posts/{id}"), Some(&cookie))
        .await
        .json();
    let card = &thread["post"]["link_preview"];
    assert_eq!(card["url"], link);
    assert_eq!(card["domain"], "127.0.0.1");
    assert_eq!(card["title"], "Rust & SQLite");
    assert_eq!(card["description"], "A write-up.");
    assert_eq!(card["site_name"], "Example Blog");
    let image = card["image_url"].as_str().expect("image is copied");
    assert!(
        image.starts_with("/media/previews/") && image.ends_with(".webp"),
        "{image}"
    );
    assert!(
        app.media_dir
            .join(image.trim_start_matches("/media/"))
            .exists()
    );
    assert!(card["image_width"].as_i64().expect("width") <= 1200);

    // The composer asks for the same URL: served from the stored row.
    let preview = app
        .get(&format!("/api/v1/link-preview?url={link}"), Some(&cookie))
        .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json()["title"], "Rust & SQLite");

    // A page with nothing to show gives no card.
    let bare = app
        .get(
            &format!("/api/v1/link-preview?url={base}/bare"),
            Some(&cookie),
        )
        .await;
    assert_eq!(bare.status, StatusCode::OK);
    assert!(bare.json().is_null());

    // Only links, spelled the way a post would store them.
    for bad in ["notalink", "ftp://example.com/x", "https://example.com/x."] {
        let response = app
            .get(&format!("/api/v1/link-preview?url={bad}"), Some(&cookie))
            .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let anonymous = app
        .get(&format!("/api/v1/link-preview?url={link}"), None)
        .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn private_addresses_are_never_fetched() {
    let base = site().await;
    // The real setting: only public addresses.
    let app = TestApp::with_config(|config| config.allow_private_links = false).await;
    let cookie = app.signup("writer").await;

    for url in [
        format!("{base}/article"),
        "http://localhost/article".to_owned(),
        "http://169.254.169.254/latest/meta-data".to_owned(),
        "http://[::1]/".to_owned(),
    ] {
        let response = app
            .get(&format!("/api/v1/link-preview?url={url}"), Some(&cookie))
            .await;
        assert_eq!(response.status, StatusCode::OK, "{url}");
        assert!(response.json().is_null(), "{url} must not be fetched");
    }
}

/// A page that fails its first `failures` requests, and counts them all.
async fn flaky_site(failures: usize) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    let png = sample_png(1200, 630);
    let app = Router::new()
        .route(
            "/page",
            get(move || {
                let n = counter.fetch_add(1, Ordering::SeqCst);
                async move {
                    if n < failures {
                        return (
                            StatusCode::SERVICE_UNAVAILABLE,
                            [(header::CONTENT_TYPE, "text/html")],
                            "",
                        )
                            .into_response();
                    }
                    // Slow enough that two fetches would overlap.
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    (
                        [(header::CONTENT_TYPE, "text/html")],
                        r#"<html><head><meta property="og:title" content="Back up">
                           <meta property="og:image" content="/card.png"></head></html>"#,
                    )
                        .into_response()
                }
            }),
        )
        .route(
            "/card.png",
            get(move || {
                let png = png.clone();
                async move { ([(header::CONTENT_TYPE, "image/png")], png) }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    (format!("http://{address}"), hits)
}

use axum::response::IntoResponse;

#[tokio::test]
async fn a_failed_composer_fetch_is_retried_once_the_post_is_published() {
    let (base, _) = flaky_site(1).await;
    let app = TestApp::new().await;
    let cookie = app.signup("writer").await;
    let link = format!("{base}/page");

    // While writing: the site is down.
    let early = app
        .get(&format!("/api/v1/link-preview?url={link}"), Some(&cookie))
        .await;
    assert_eq!(early.status, StatusCode::OK);
    assert!(early.json().is_null());

    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let created = app
        .json(
            Method::POST,
            "/api/v1/posts",
            Some(&cookie),
            Some(json!({ "posts": [{ "body": format!("Read {link}") }] })),
        )
        .await;
    let id = created.json()["posts"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned();

    // The worker tries again, once.
    assert_eq!(
        links::process_pending(&app.state).await.expect("process"),
        1
    );
    assert_eq!(
        links::process_pending(&app.state).await.expect("process"),
        0
    );
    let thread = app
        .get(&format!("/api/v1/posts/{id}"), Some(&cookie))
        .await
        .json();
    assert_eq!(thread["post"]["link_preview"]["title"], "Back up");
}

#[tokio::test]
async fn one_url_is_fetched_once_at_a_time() {
    let (base, hits) = flaky_site(0).await;
    let app = TestApp::new().await;
    let link = format!("{base}/page");

    let (a, b) = tokio::join!(
        links::preview(&app.state, &link),
        links::preview(&app.state, &link)
    );
    let (a, b) = (a.expect("a").expect("card"), b.expect("b").expect("card"));
    assert_eq!(
        hits.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "fetched once"
    );
    // Both got the same stored image, and it's still there.
    assert_eq!(a.image_path, b.image_path);
    let path = a.image_path.expect("image");
    assert!(app.media_dir.join(&path).exists(), "{path}");
}
