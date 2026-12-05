mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use common::TestApp;
use serde_json::json;

#[tokio::test]
async fn signup_logs_in_with_a_secure_cookie() {
    let app = TestApp::new().await;
    let response = app
        .json(
            Method::POST,
            "/api/v1/auth/signup",
            None,
            Some(json!({
                "username": "Ada",
                "email": "Ada@Example.com",
                "display_name": "  Ada   Lovelace ",
                "password": "correct horse battery",
            })),
        )
        .await;

    assert_eq!(response.status, StatusCode::CREATED);
    let set_cookie = response.headers[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));

    let body = response.json();
    assert_eq!(body["profile"]["username"], "Ada");
    assert_eq!(body["profile"]["display_name"], "Ada Lovelace");
    assert_eq!(body["email"], "ada@example.com");
    assert!(body["profile"].get("password_hash").is_none());

    let cookie = response.session_cookie().unwrap();
    let me = app.get("/api/v1/auth/me", Some(&cookie)).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.json()["profile"]["username"], "Ada");

    let anonymous = app.get("/api/v1/auth/me", None).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn signup_reports_every_invalid_field_at_once() {
    let app = TestApp::new().await;
    let response = app
        .json(
            Method::POST,
            "/api/v1/auth/signup",
            None,
            Some(json!({
                "username": "a",
                "email": "not-an-email",
                "display_name": "   ",
                "password": "short",
            })),
        )
        .await;

    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(response.json()["error"]["code"], "validation");
    let mut fields = response.error_fields();
    fields.sort();
    assert_eq!(fields, ["display_name", "email", "password", "username"]);
}

#[tokio::test]
async fn usernames_and_emails_are_unique_ignoring_case() {
    let app = TestApp::new().await;
    app.signup("ada").await;

    let same_username = app
        .json(
            Method::POST,
            "/api/v1/auth/signup",
            None,
            Some(json!({
                "username": "ADA",
                "email": "other@example.com",
                "display_name": "Imposter",
                "password": "correct horse battery",
            })),
        )
        .await;
    assert_eq!(same_username.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(same_username.error_fields(), ["username"]);

    let same_email = app
        .json(
            Method::POST,
            "/api/v1/auth/signup",
            None,
            Some(json!({
                "username": "grace",
                "email": "ADA@example.com",
                "display_name": "Grace",
                "password": "correct horse battery",
            })),
        )
        .await;
    assert_eq!(same_email.error_fields(), ["email"]);
}

#[tokio::test]
async fn login_accepts_username_or_email_and_hides_which_part_was_wrong() {
    let app = TestApp::new().await;
    app.signup("ada").await;

    for login in ["ada", "@ADA", "ada@example.com"] {
        let response = app
            .json(
                Method::POST,
                "/api/v1/auth/login",
                None,
                Some(json!({ "login": login, "password": "correct horse battery" })),
            )
            .await;
        assert_eq!(response.status, StatusCode::OK, "login as {login}");
        assert!(response.session_cookie().is_some());
    }

    let wrong_password = app
        .json(
            Method::POST,
            "/api/v1/auth/login",
            None,
            Some(json!({ "login": "ada", "password": "nope nope nope" })),
        )
        .await;
    let unknown_user = app
        .json(
            Method::POST,
            "/api/v1/auth/login",
            None,
            Some(json!({ "login": "nobody", "password": "correct horse battery" })),
        )
        .await;

    assert_eq!(wrong_password.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong_password.json(), unknown_user.json());
    assert_eq!(
        wrong_password.json()["error"]["code"],
        "invalid_credentials"
    );
}

#[tokio::test]
async fn logout_ends_the_session() {
    let app = TestApp::new().await;
    let cookie = app.signup("ada").await;

    let logout = app
        .json(Method::POST, "/api/v1/auth/logout", Some(&cookie), None)
        .await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    assert!(
        logout.headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );

    let me = app.get("/api/v1/auth/me", Some(&cookie)).await;
    assert_eq!(me.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn writes_without_the_csrf_header_are_rejected() {
    let app = TestApp::new().await;
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"login":"ada","password":"x"}"#))
        .unwrap();

    let response = app.send(request).await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert_eq!(response.json()["error"]["code"], "csrf");
}

#[tokio::test]
async fn username_availability_gives_live_feedback() {
    let app = TestApp::new().await;
    app.signup("ada").await;

    let taken = app
        .get("/api/v1/auth/username-available?username=ADA", None)
        .await;
    assert_eq!(taken.json()["available"], false);
    assert_eq!(taken.json()["message"], "That username is taken.");

    let invalid = app
        .get("/api/v1/auth/username-available?username=no%20spaces", None)
        .await;
    assert_eq!(invalid.json()["available"], false);

    let reserved = app
        .get("/api/v1/auth/username-available?username=settings", None)
        .await;
    assert_eq!(reserved.json()["available"], false);

    let free = app
        .get("/api/v1/auth/username-available?username=grace", None)
        .await;
    assert_eq!(free.json()["available"], true);
}

#[tokio::test]
async fn malformed_json_gets_a_json_error() {
    let app = TestApp::new().await;
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/login")
        .header("x-althing-csrf", "1")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{not json"))
        .unwrap();

    let response = app.send(request).await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.json()["error"]["code"], "bad_request");
}
