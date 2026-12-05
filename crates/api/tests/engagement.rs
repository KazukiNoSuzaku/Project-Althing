mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::{Value, json};

async fn publish(app: &TestApp, cookie: &str, body: Value) -> String {
    let response = app
        .json(Method::POST, "/api/v1/posts", Some(cookie), Some(body))
        .await;
    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "{:?}",
        response.json()
    );
    response.json()["posts"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned()
}

async fn text(app: &TestApp, cookie: &str, text: &str) -> String {
    publish(app, cookie, json!({ "posts": [{ "body": text }] })).await
}

async fn react(
    app: &TestApp,
    cookie: &str,
    method: Method,
    post: &str,
    what: &str,
) -> common::TestResponse {
    app.json(
        method,
        &format!("/api/v1/posts/{post}/{what}"),
        Some(cookie),
        None,
    )
    .await
}

fn items(page: &Value) -> &Vec<Value> {
    page["items"].as_array().expect("items")
}

#[tokio::test]
async fn likes_are_idempotent_and_counted() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let post = text(&app, &ada, "like me").await;

    let first = react(&app, &bob, Method::POST, &post, "like").await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.json()["like_count"], 1);
    assert_eq!(first.json()["viewer"]["liked"], true);
    // Liking again changes nothing.
    assert_eq!(
        react(&app, &bob, Method::POST, &post, "like").await.json()["like_count"],
        1
    );
    react(&app, &ada, Method::POST, &post, "like").await;

    // Each viewer sees their own state on the post.
    let seen_by_bob = app
        .get(&format!("/api/v1/posts/{post}"), Some(&bob))
        .await
        .json();
    assert_eq!(seen_by_bob["post"]["like_count"], 2);
    assert_eq!(seen_by_bob["post"]["viewer"]["liked"], true);
    let seen_logged_out = app.get(&format!("/api/v1/posts/{post}"), None).await.json();
    assert_eq!(seen_logged_out["post"]["viewer"]["liked"], false);

    let undone = react(&app, &bob, Method::DELETE, &post, "like")
        .await
        .json();
    assert_eq!(undone["like_count"], 1);
    assert_eq!(undone["viewer"]["liked"], false);
    // Unliking twice doesn't go below the real count.
    assert_eq!(
        react(&app, &bob, Method::DELETE, &post, "like")
            .await
            .json()["like_count"],
        1
    );

    // Ada's likes tab.
    let likes = app
        .get("/api/v1/users/ada/posts?tab=likes", None)
        .await
        .json();
    assert_eq!(items(&likes)[0]["post"]["id"], post.as_str());
}

#[tokio::test]
async fn reposts_appear_in_followers_feeds_and_profiles() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cyd = app.signup("cyd").await;
    let post = text(&app, &ada, "worth sharing").await;
    text(&app, &bob, "bob's own").await;

    // Cyd follows Bob only; Bob reposts Ada.
    app.json(Method::POST, "/api/v1/users/bob/follow", Some(&cyd), None)
        .await;
    let response = react(&app, &bob, Method::POST, &post, "repost").await;
    assert_eq!(response.json()["repost_count"], 1);

    let feed = app.get("/api/v1/feed/following", Some(&cyd)).await.json();
    let feed = items(&feed);
    assert_eq!(feed.len(), 2);
    assert_eq!(feed[0]["post"]["id"], post.as_str(), "the repost is newest");
    assert_eq!(feed[0]["reposted_by"]["username"], "bob");
    assert!(feed[1]["reposted_by"].is_null());

    // Bob's profile shows the repost too.
    let profile = app.get("/api/v1/users/bob/posts", None).await.json();
    assert_eq!(items(&profile)[0]["reposted_by"]["username"], "bob");

    // Undoing the repost removes it.
    react(&app, &bob, Method::DELETE, &post, "repost").await;
    let feed = app.get("/api/v1/feed/following", Some(&cyd)).await.json();
    assert_eq!(items(&feed).len(), 1);
}

#[tokio::test]
async fn bookmarks_are_private() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let first = text(&app, &ada, "first").await;
    let second = text(&app, &ada, "second").await;

    react(&app, &bob, Method::POST, &second, "bookmark").await;
    react(&app, &bob, Method::POST, &first, "bookmark").await;
    let saved = app.get("/api/v1/bookmarks", Some(&bob)).await.json();
    let ids: Vec<&str> = items(&saved)
        .iter()
        .map(|i| i["post"]["id"].as_str().expect("id"))
        .collect();
    assert_eq!(
        ids,
        vec![first.as_str(), second.as_str()],
        "most recently saved first"
    );
    assert_eq!(items(&saved)[0]["post"]["viewer"]["bookmarked"], true);

    // Nobody else sees them, and the author sees no count.
    assert!(items(&app.get("/api/v1/bookmarks", Some(&ada)).await.json()).is_empty());
    assert_eq!(
        app.get("/api/v1/bookmarks", None).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn quote_posts_embed_the_original() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let original = text(&app, &ada, "original thought").await;

    let quote = publish(
        &app,
        &bob,
        json!({ "quote_of": original, "posts": [{ "body": "so true" }] }),
    )
    .await;
    let view = app
        .get(&format!("/api/v1/posts/{quote}"), None)
        .await
        .json();
    assert_eq!(view["post"]["quote"]["id"], original.as_str());
    assert_eq!(view["post"]["quote"]["body"], "original thought");
    assert_eq!(view["post"]["quote"]["author"]["username"], "ada");

    let original_view = app
        .get(&format!("/api/v1/posts/{original}"), None)
        .await
        .json();
    assert_eq!(original_view["post"]["quote_count"], 1);

    // When the original is deleted, the quote stays but the embed is gone.
    app.json(
        Method::DELETE,
        &format!("/api/v1/posts/{original}"),
        Some(&ada),
        None,
    )
    .await;
    let view = app
        .get(&format!("/api/v1/posts/{quote}"), None)
        .await
        .json();
    assert_eq!(
        view["post"]["quote_of_id"],
        Value::Null,
        "cleared by ON DELETE SET NULL"
    );
    assert!(view["post"]["quote"].is_null());

    // A deleted post can't be quoted.
    let response = app
        .json(
            Method::POST,
            "/api/v1/posts",
            Some(&bob),
            Some(json!({ "quote_of": original, "posts": [{ "body": "late" }] })),
        )
        .await;
    assert_eq!(response.status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn counters_follow_replies_and_deletes() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let post = text(&app, &ada, "parent").await;
    let reply = publish(
        &app,
        &bob,
        json!({ "reply_to": post, "posts": [{ "body": "a" }, { "body": "b" }] }),
    )
    .await;

    let count = |v: Value| v["post"]["reply_count"].clone();
    assert_eq!(
        count(app.get(&format!("/api/v1/posts/{post}"), None).await.json()),
        1
    );
    assert_eq!(
        count(
            app.get(&format!("/api/v1/posts/{reply}"), None)
                .await
                .json()
        ),
        1
    );

    react(&app, &ada, Method::POST, &reply, "like").await;
    app.json(
        Method::DELETE,
        &format!("/api/v1/posts/{reply}"),
        Some(&bob),
        None,
    )
    .await;
    assert_eq!(
        count(app.get(&format!("/api/v1/posts/{post}"), None).await.json()),
        0
    );

    // The reply is a tombstone now (it has a reply of its own); its likes are gone.
    let tombstone = app
        .get(&format!("/api/v1/posts/{reply}"), None)
        .await
        .json();
    assert_eq!(tombstone["post"]["deleted"], true);
    assert_eq!(tombstone["post"]["like_count"], 0);
    assert_eq!(
        react(&app, &ada, Method::POST, &reply, "like").await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn blocked_users_cannot_engage() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let post = text(&app, &ada, "not for bob").await;
    app.json(Method::POST, "/api/v1/users/bob/block", Some(&ada), None)
        .await;

    for what in ["like", "repost", "bookmark"] {
        assert_eq!(
            react(&app, &bob, Method::POST, &post, what).await.status,
            StatusCode::NOT_FOUND
        );
    }
}
