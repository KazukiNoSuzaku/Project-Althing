//! The fetcher against a real local HTTP server. Loopback is normally
//! refused, so these run with `allow_private` (the refusal itself is
//! tested in the crate's unit tests).

use althing_unfurl::{FetchConfig, FetchError, Fetcher, MAX_IMAGE_BYTES, Url};
use axum::{
    Router,
    http::{StatusCode, header},
    response::{IntoResponse, Redirect},
    routing::get,
};

async fn serve() -> String {
    let app = Router::new()
        .route(
            "/article",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    r#"<html><head><meta property="og:title" content="Hello"><meta property="og:image" content="/img.png"></head></html>"#,
                )
            }),
        )
        .route("/hop1", get(|| async { Redirect::temporary("/hop2") }))
        .route("/hop2", get(|| async { Redirect::permanent("/article") }))
        .route("/loop", get(|| async { Redirect::temporary("/loop") }))
        .route("/json", get(|| async { ([(header::CONTENT_TYPE, "application/json")], "{}") }))
        .route("/gone", get(|| async { StatusCode::GONE }))
        .route(
            "/huge.png",
            get(|| async { ([(header::CONTENT_TYPE, "image/png")], vec![0u8; MAX_IMAGE_BYTES + 1]).into_response() }),
        )
        .route(
            "/img.png",
            get(|| async { ([(header::CONTENT_TYPE, "image/png")], vec![1u8; 10]).into_response() }),
        )
        .route(
            "/big-page",
            get(|| async {
                let mut page = String::from(r#"<head><meta property="og:title" content="Big"></head><body>"#);
                page.push_str(&"x".repeat(3 * 1024 * 1024));
                ([(header::CONTENT_TYPE, "text/html")], page)
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

fn fetcher() -> Fetcher {
    Fetcher::new(&FetchConfig {
        allow_private: true,
        ..FetchConfig::default()
    })
    .expect("client")
}

fn url(base: &str, path: &str) -> Url {
    Url::parse(&format!("{base}{path}")).expect("url")
}

#[tokio::test]
async fn reads_a_page_through_redirects() {
    let base = serve().await;
    let fetcher = fetcher();
    let meta = fetcher.page(&url(&base, "/hop1")).await.expect("page");
    assert_eq!(meta.title.as_deref(), Some("Hello"));
    // Relative image URLs resolve against the page's final URL.
    assert_eq!(meta.image, Some(url(&base, "/img.png")));
    assert_eq!(
        fetcher
            .image(&url(&base, "/img.png"))
            .await
            .expect("image")
            .len(),
        10
    );
}

#[tokio::test]
async fn gives_up_on_bad_responses() {
    let base = serve().await;
    let fetcher = fetcher();
    assert!(matches!(
        fetcher.page(&url(&base, "/loop")).await,
        Err(FetchError::TooManyRedirects)
    ));
    assert!(matches!(
        fetcher.page(&url(&base, "/json")).await,
        Err(FetchError::ContentType(_))
    ));
    assert!(matches!(
        fetcher.page(&url(&base, "/gone")).await,
        Err(FetchError::Status(StatusCode::GONE))
    ));
    assert!(matches!(
        fetcher.image(&url(&base, "/huge.png")).await,
        Err(FetchError::TooLarge(_))
    ));
    assert!(matches!(
        fetcher.image(&url(&base, "/article")).await,
        Err(FetchError::ContentType(_))
    ));
    // A huge page is read only as far as the cap: its head is enough.
    let meta = fetcher.page(&url(&base, "/big-page")).await.expect("page");
    assert_eq!(meta.title.as_deref(), Some("Big"));
}

#[tokio::test]
async fn production_settings_refuse_the_same_server() {
    let base = serve().await;
    let strict = Fetcher::new(&FetchConfig::default()).expect("client");
    // Loopback with a non-default port: refused before any request.
    assert!(strict.page(&url(&base, "/article")).await.is_err());
}
