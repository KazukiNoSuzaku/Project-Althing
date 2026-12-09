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

/// A log-in from a given address (the app trusts `X-Forwarded-For`).
async fn login_from(app: &TestApp, ip: &str, login: &str, password: &str) -> StatusCode {
    let request = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/login")
        .header(althing_api::csrf::CSRF_HEADER, "1")
        .header("x-forwarded-for", ip)
        .header(header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from(
            json!({ "login": login, "password": password }).to_string(),
        ))
        .expect("request");
    app.send(request).await.status
}

#[tokio::test]
async fn guessing_from_elsewhere_does_not_lock_the_owner_out() {
    let app = TestApp::with_config(|config| {
        config.trust_proxy = true;
        // Room per address, so what's tested is the per-account limit.
        config.rate_limits = RateLimits {
            login_per_ip: Quota::new(10, HOUR),
            ..tight()
        };
    })
    .await;
    app.signup("ada").await;
    let right = "correct horse battery";

    // Someone guesses from their address, naming the account three ways:
    // it's one account, so the second failure uses up the limit.
    assert_eq!(
        login_from(&app, "203.0.113.9", "ada", "x").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login_from(&app, "203.0.113.9", "@ada", "y").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login_from(&app, "203.0.113.9", "ada@example.com", "z").await,
        StatusCode::TOO_MANY_REQUESTS
    );

    // Ada, from her own address, still gets in.
    assert_eq!(
        login_from(&app, "198.51.100.7", "ada", right).await,
        StatusCode::OK
    );

    // Only failures count, and logging in clears them.
    assert_eq!(
        login_from(&app, "198.51.100.8", "ada", "typo").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login_from(&app, "198.51.100.8", "ada", right).await,
        StatusCode::OK
    );
    assert_eq!(
        login_from(&app, "198.51.100.8", "ada", "typo").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login_from(&app, "198.51.100.8", "ada", "typo").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login_from(&app, "198.51.100.8", "ada", right).await,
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

#[tokio::test]
async fn retries_and_invalid_posts_do_not_use_the_quota() {
    let app = TestApp::with_limits(RateLimits {
        posts_per_user: Quota::new(2, HOUR),
        ..RateLimits::unlimited()
    })
    .await;
    let ada = app.signup("ada").await;
    let post = |body: &'static str, client_id: &'static str| {
        let (app, ada) = (&app, &ada);
        async move {
            app.json(
                Method::POST,
                "/api/v1/posts",
                Some(ada),
                Some(json!({ "client_id": client_id, "posts": [{ "body": body }] })),
            )
            .await
            .status
        }
    };
    // Refused as invalid: not counted.
    assert_eq!(post("", "empty-1").await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(post("one", "first").await, StatusCode::CREATED);
    assert_eq!(post("two", "second").await, StatusCode::CREATED);
    // The quota is used up, but a retry of a publish that went through
    // still gets its posts back.
    assert_eq!(post("one", "first").await, StatusCode::CREATED);
    assert_eq!(post("three", "third").await, StatusCode::TOO_MANY_REQUESTS);
}
