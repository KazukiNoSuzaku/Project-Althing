mod common;

use axum::http::StatusCode;
use common::TestApp;

#[tokio::test]
async fn health_reports_ok() {
    let app = TestApp::new().await;
    let response = app.get("/api/v1/health", None).await;

    assert_eq!(response.status, StatusCode::OK);
    assert!(response.headers.contains_key("x-request-id"));
    assert_eq!(response.json()["status"], "ok");
    assert_eq!(response.json()["database"], "ok");
}

#[tokio::test]
async fn unknown_api_route_returns_json_404() {
    let app = TestApp::new().await;
    let response = app.get("/api/v1/does-not-exist", None).await;

    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert_eq!(response.json()["error"]["code"], "not_found");
}
