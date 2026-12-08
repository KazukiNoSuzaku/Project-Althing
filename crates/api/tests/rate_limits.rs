mod common;

use std::time::Duration;

use althing_api::{RateLimits, rate_limit::Quota};
use axum::http::{Method, StatusCode, header};
use common::TestApp;
use serde_json::json;

const HOUR: Duration = Duration::from_secs(3600);

fn tight() -> RateLimits {
    RateLimits {
        login_per_ip: Quota::new(4, HOUR),
        login_per_account: Quota::new(2, HOUR),
        signup_per_ip: Quota::new(3, HOUR),
        posts_per_user: Quota::new(2, HOUR),
        ..RateLimits::unlimited()
    }
}

async fn login(app: &TestApp, login: &str, password: &str) -> common::TestResponse {
    app.json(
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": login, "password": password })),
    )
    .await
}

#[tokio::test]
async fn limits_password_guessing_per_account_and_per_address() {
    let app = TestApp::with_limits(tight()).await;
    app.signup("ada").await;

    assert_eq!(
        login(&app, "ada", "wrong one").await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login(&app, "ADA", "wrong two").await.status,
        StatusCode::UNAUTHORIZED
    );
    // A third try at the same account (whatever its case) waits, even with
    // the right password.
    let blocked = login(&app, "ada", "correct horse battery").await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.json()["error"]["code"], "rate_limited");
    let retry: u64 = blocked.headers[header::RETRY_AFTER]
        .to_str()
        .expect("header")
        .parse()
        .expect("seconds");
    assert!((3590..=3600).contains(&retry), "retry after {retry}s");
    assert!(
        blocked.json()["error"]["message"]
            .as_str()
            .expect("message")
            .contains("minutes")
    );

    // Another account is fine, until this address has used its attempts.
    assert_eq!(
        login(&app, "grace", "nope").await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login(&app, "linus", "nope").await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn limits_signups_per_address() {
    let app = TestApp::with_limits(tight()).await;
    for name in ["ada", "bob", "cyd"] {
        app.signup(name).await;
    }
    let fourth = app
        .json(
            Method::POST,
            "/api/v1/auth/signup",
            None,
            Some(json!({
                "username": "dee",
                "email": "dee@example.com",
                "display_name": "Dee",
                "password": "correct horse battery",
            })),
        )
        .await;
    assert_eq!(fourth.status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn limits_posting_per_account() {
    let app = TestApp::with_limits(RateLimits {
        posts_per_user: Quota::new(2, HOUR),
        ..RateLimits::unlimited()
    })
    .await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let post = |cookie: String| {
        let app = &app;
        async move {
            app.json(
                Method::POST,
                "/api/v1/posts",
                Some(&cookie),
                Some(json!({ "posts": [{ "body": "hello" }] })),
            )
            .await
            .status
        }
    };
    assert_eq!(post(ada.clone()).await, StatusCode::CREATED);
    assert_eq!(post(ada.clone()).await, StatusCode::CREATED);
    assert_eq!(post(ada.clone()).await, StatusCode::TOO_MANY_REQUESTS);
    // Limits are per account.
    assert_eq!(post(bob).await, StatusCode::CREATED);
}
