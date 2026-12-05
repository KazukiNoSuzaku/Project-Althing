mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::{Value, json};

async fn publish(
    app: &TestApp,
    cookie: &str,
    text: &str,
    reply_to: Option<&str>,
) -> common::TestResponse {
    app.json(
        Method::POST,
        "/api/v1/posts",
        Some(cookie),
        Some(json!({ "reply_to": reply_to, "posts": [{ "body": text }] })),
    )
    .await
}

fn bodies(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["post"]["body"].as_str().expect("body").to_owned())
        .collect()
}

#[tokio::test]
async fn follow_and_unfollow() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;

    let response = app
        .json(Method::POST, "/api/v1/users/bob/follow", Some(&ada), None)
        .await;
    assert_eq!(response.status, StatusCode::OK);
    let profile = response.json();
    assert_eq!(profile["followers_count"], 1);
    assert_eq!(profile["viewer"]["following"], true);
    assert_eq!(profile["username"], "bob"); // the profile is flattened in

    // Following twice is harmless.
    let again = app
        .json(Method::POST, "/api/v1/users/bob/follow", Some(&ada), None)
        .await;
    assert_eq!(again.json()["followers_count"], 1);

    // Bob sees that Ada follows him.
    let seen_by_bob = app.get("/api/v1/users/ada", Some(&bob)).await.json();
    assert_eq!(seen_by_bob["viewer"]["followed_by"], true);
    assert_eq!(seen_by_bob["following_count"], 1);

    let followers = app
        .get("/api/v1/users/bob/followers", Some(&bob))
        .await
        .json();
    assert_eq!(followers["items"][0]["profile"]["username"], "ada");
    assert_eq!(followers["items"][0]["viewer"]["followed_by"], true);

    let response = app
        .json(Method::DELETE, "/api/v1/users/bob/follow", Some(&ada), None)
        .await;
    assert_eq!(response.json()["followers_count"], 0);

    let response = app
        .json(Method::POST, "/api/v1/users/ada/follow", Some(&ada), None)
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn following_feed_shows_followed_accounts_and_their_conversations() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cy = app.signup("cyd").await;

    publish(&app, &ada, "ada's own", None).await;
    let bob_post = publish(&app, &bob, "bob", None).await.json()["posts"][0]["id"].clone();
    publish(&app, &cy, "cyd, not followed", None).await;
    // Cy replying to Bob: Ada follows Bob but not Cy, so it's hidden.
    publish(&app, &cy, "cyd replies to bob", bob_post.as_str()).await;

    app.json(Method::POST, "/api/v1/users/bob/follow", Some(&ada), None)
        .await;
    let feed = app.get("/api/v1/feed/following", Some(&ada)).await.json();
    assert_eq!(bodies(&feed), vec!["bob", "ada's own"]);
}

#[tokio::test]
async fn following_lists_page_with_a_cursor() {
    let app = TestApp::new().await;
    app.signup("star").await;
    for n in 0..5 {
        let fan = app.signup(&format!("fan{n}")).await;
        app.json(Method::POST, "/api/v1/users/star/follow", Some(&fan), None)
            .await;
    }

    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let uri = match &cursor {
            Some(c) => format!("/api/v1/users/star/followers?limit=2&cursor={c}"),
            None => "/api/v1/users/star/followers?limit=2".to_owned(),
        };
        let page = app.get(&uri, None).await.json();
        for item in page["items"].as_array().expect("items") {
            seen.push(
                item["profile"]["username"]
                    .as_str()
                    .expect("name")
                    .to_owned(),
            );
        }
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    seen.sort();
    assert_eq!(seen, vec!["fan0", "fan1", "fan2", "fan3", "fan4"]);
}

#[tokio::test]
async fn blocking_cuts_both_ways() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;

    app.json(Method::POST, "/api/v1/users/bob/follow", Some(&ada), None)
        .await;
    app.json(Method::POST, "/api/v1/users/ada/follow", Some(&bob), None)
        .await;
    let ada_post = publish(&app, &ada, "from ada", None).await.json()["posts"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    publish(&app, &bob, "from bob", None).await;

    let response = app
        .json(Method::POST, "/api/v1/users/bob/block", Some(&ada), None)
        .await;
    assert_eq!(response.status, StatusCode::OK);
    let profile = response.json();
    assert_eq!(profile["viewer"]["blocking"], true);
    assert_eq!(profile["followers_count"], 0, "follows are removed");
    assert_eq!(profile["following_count"], 0);

    // Neither sees the other's posts.
    assert_eq!(
        bodies(&app.get("/api/v1/feed/latest", Some(&ada)).await.json()),
        vec!["from ada"]
    );
    assert_eq!(
        bodies(&app.get("/api/v1/feed/latest", Some(&bob)).await.json()),
        vec!["from bob"]
    );
    let hidden = app
        .get(&format!("/api/v1/posts/{ada_post}"), Some(&bob))
        .await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);

    // Bob can't follow Ada or reply to her.
    let response = app
        .json(Method::POST, "/api/v1/users/ada/follow", Some(&bob), None)
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert_eq!(
        publish(&app, &bob, "hey", Some(&ada_post)).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.get("/api/v1/users/ada", Some(&bob)).await.json()["viewer"]["blocked_by"],
        true
    );

    // Unblocking restores visibility (but not the follows).
    app.json(Method::DELETE, "/api/v1/users/bob/block", Some(&ada), None)
        .await;
    assert_eq!(
        app.get(&format!("/api/v1/posts/{ada_post}"), Some(&bob))
            .await
            .status,
        StatusCode::OK
    );
}
