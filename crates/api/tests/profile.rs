mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use common::{TestApp, sample_png};
use serde_json::json;

#[tokio::test]
async fn public_profile_is_case_insensitive_and_hides_private_fields() {
    let app = TestApp::new().await;
    app.signup("Ada").await;

    let response = app.get("/api/v1/users/ada", None).await;
    assert_eq!(response.status, StatusCode::OK);
    let body = response.json();
    assert_eq!(body["username"], "Ada");
    assert!(body.get("email").is_none());
    assert!(body.get("password_hash").is_none());
    assert!(body["joined_at"].as_i64().unwrap() > 0);

    let missing = app.get("/api/v1/users/nobody", None).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn editing_the_profile_validates_and_normalizes() {
    let app = TestApp::new().await;
    let cookie = app.signup("ada").await;

    let invalid = app
        .json(
            Method::PATCH,
            "/api/v1/users/me",
            Some(&cookie),
            Some(json!({
                "display_name": "",
                "bio": "x".repeat(161),
                "location": "London",
                "website": "javascript://alert(1)",
            })),
        )
        .await;
    assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
    let mut fields = invalid.error_fields();
    fields.sort();
    assert_eq!(fields, ["bio", "display_name", "website"]);

    let saved = app
        .json(
            Method::PATCH,
            "/api/v1/users/me",
            Some(&cookie),
            Some(json!({
                "display_name": "Ada Lovelace",
                "bio": "First programmer.\nAnalytical Engine enthusiast.",
                "location": " London ",
                "website": "ada.dev",
            })),
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK);
    assert_eq!(saved.json()["profile"]["website"], "https://ada.dev");
    assert_eq!(saved.json()["profile"]["location"], "London");

    let public = app.get("/api/v1/users/ada", None).await.json();
    assert_eq!(public["display_name"], "Ada Lovelace");
}

#[tokio::test]
async fn editing_requires_login() {
    let app = TestApp::new().await;
    let response = app
        .json(
            Method::PATCH,
            "/api/v1/users/me",
            None,
            Some(json!({"display_name": "x", "bio": "", "location": "", "website": ""})),
        )
        .await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn avatar_upload_replace_and_remove() {
    let app = TestApp::new().await;
    let cookie = app.signup("ada").await;

    // Upload: processed to WebP and served with long-lived caching.
    let first = app
        .upload("/api/v1/users/me/avatar", &cookie, &sample_png(800, 600))
        .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json());
    let first_url = first.json()["profile"]["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(first_url.starts_with("/media/avatars/") && first_url.ends_with(".webp"));

    let served = app
        .send(Request::get(&first_url).body(Body::empty()).unwrap())
        .await;
    assert_eq!(served.status, StatusCode::OK);
    assert_eq!(served.headers[header::CONTENT_TYPE], "image/webp");
    assert!(
        served.headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    assert_eq!(&served.body[8..12], b"WEBP");

    // Replace: the old file is deleted.
    let second = app
        .upload("/api/v1/users/me/avatar", &cookie, &sample_png(300, 300))
        .await;
    let second_url = second.json()["profile"]["avatar_url"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(first_url, second_url);
    let first_file = app.media_dir.join(first_url.trim_start_matches("/media/"));
    assert!(!first_file.exists(), "old avatar should be deleted");

    // Remove.
    let removed = app
        .json(
            Method::DELETE,
            "/api/v1/users/me/avatar",
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(removed.status, StatusCode::OK);
    assert!(removed.json()["profile"]["avatar_url"].is_null());
}

#[tokio::test]
async fn banner_upload_produces_a_wide_image() {
    let app = TestApp::new().await;
    let cookie = app.signup("ada").await;

    let response = app
        .upload("/api/v1/users/me/banner", &cookie, &sample_png(1000, 1000))
        .await;
    assert_eq!(response.status, StatusCode::OK);
    let url = response.json()["profile"]["banner_url"]
        .as_str()
        .unwrap()
        .to_owned();
    let bytes = std::fs::read(app.media_dir.join(url.trim_start_matches("/media/"))).unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (1500, 500));
}

#[tokio::test]
async fn non_images_are_rejected() {
    let app = TestApp::new().await;
    let cookie = app.signup("ada").await;

    let response = app
        .upload(
            "/api/v1/users/me/avatar",
            &cookie,
            b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>",
        )
        .await;
    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(response.json()["error"]["code"], "invalid_image");
}
