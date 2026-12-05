mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, sample_png};
use serde_json::{Value, json};

async fn post(app: &TestApp, cookie: &str, body: Value) -> common::TestResponse {
    app.json(Method::POST, "/api/v1/posts", Some(cookie), Some(body))
        .await
}

/// Publishes one text post and returns its ID.
async fn publish(app: &TestApp, cookie: &str, text: &str, reply_to: Option<&str>) -> String {
    let response = post(
        app,
        cookie,
        json!({ "reply_to": reply_to, "posts": [{ "body": text }] }),
    )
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

fn ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["post"]["id"].as_str().expect("id").to_owned())
        .collect()
}

#[tokio::test]
async fn creates_and_reads_a_post() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;

    let response = post(
        &app,
        &ada,
        json!({ "posts": [{ "body": "  Hello,\n\n\n\nworld  " }] }),
    )
    .await;
    assert_eq!(response.status, StatusCode::CREATED);
    let created = &response.json()["posts"][0];
    assert_eq!(created["body"], "Hello,\n\nworld");
    assert_eq!(created["author"]["username"], "ada");
    assert_eq!(created["root_id"], created["id"]);
    assert_eq!(created["deleted"], false);

    let id = created["id"].as_str().expect("id");
    let thread = app.get(&format!("/api/v1/posts/{id}"), None).await;
    assert_eq!(thread.status, StatusCode::OK);
    assert_eq!(thread.json()["post"]["id"], id);

    let profile = app.get("/api/v1/users/ada", Some(&ada)).await.json();
    assert_eq!(profile["posts_count"], 1);
}

#[tokio::test]
async fn validates_every_post_in_a_thread() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;

    let response = post(
        &app,
        &ada,
        json!({ "posts": [{ "body": "fine" }, { "body": "   " }, { "body": "x".repeat(301) }] }),
    )
    .await;
    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response.error_fields(),
        vec!["posts.1.body", "posts.2.body"]
    );

    // Nothing was written.
    let page = app.get("/api/v1/users/ada/posts", None).await.json();
    assert!(ids(&page).is_empty());
}

#[tokio::test]
async fn threads_replies_and_conversation_view() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;

    // A three-post thread.
    let response = post(
        &app,
        &ada,
        json!({ "posts": [{ "body": "1/3" }, { "body": "2/3" }, { "body": "3/3" }] }),
    )
    .await;
    let thread: Vec<String> = response.json()["posts"]
        .as_array()
        .expect("posts")
        .iter()
        .map(|p| p["id"].as_str().expect("id").to_owned())
        .collect();
    assert_eq!(thread.len(), 3);

    // Bob replies to the middle post.
    let reply = publish(&app, &bob, "nice @ada", Some(&thread[1])).await;

    let view = app
        .get(&format!("/api/v1/posts/{}", thread[0]), Some(&bob))
        .await
        .json();
    let continuation: Vec<&str> = view["continuation"]
        .as_array()
        .expect("continuation")
        .iter()
        .map(|p| p["id"].as_str().expect("id"))
        .collect();
    assert_eq!(continuation, vec![thread[1].as_str(), thread[2].as_str()]);
    assert_eq!(view["replies"][0]["id"], reply.as_str());
    assert_eq!(view["replies"][0]["reply_to_username"], "ada");

    // From the reply, the conversation above it is shown.
    let view = app
        .get(&format!("/api/v1/posts/{reply}"), None)
        .await
        .json();
    let ancestors: Vec<&str> = view["ancestors"]
        .as_array()
        .expect("ancestors")
        .iter()
        .map(|p| p["id"].as_str().expect("id"))
        .collect();
    assert_eq!(ancestors, vec![thread[0].as_str(), thread[1].as_str()]);
    assert_eq!(view["post"]["root_id"], thread[0].as_str());

    // Profile tabs: the thread's first post is a post; the rest are replies.
    assert_eq!(
        ids(&app.get("/api/v1/users/ada/posts", None).await.json()),
        vec![thread[0].clone()]
    );
    assert_eq!(
        ids(&app
            .get("/api/v1/users/ada/posts?tab=replies", None)
            .await
            .json()),
        vec![thread[2].clone(), thread[1].clone()]
    );
    assert_eq!(
        ids(&app
            .get("/api/v1/users/bob/posts?tab=replies", None)
            .await
            .json()),
        vec![reply]
    );
}

#[tokio::test]
async fn deleting_keeps_a_tombstone_only_while_it_has_replies() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;

    let parent = publish(&app, &ada, "parent", None).await;
    let reply = publish(&app, &bob, "reply", Some(&parent)).await;

    // Only the author can delete.
    let response = app
        .json(
            Method::DELETE,
            &format!("/api/v1/posts/{parent}"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);

    let response = app
        .json(
            Method::DELETE,
            &format!("/api/v1/posts/{parent}"),
            Some(&ada),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::NO_CONTENT);

    // The reply still shows its context, as a tombstone.
    let view = app
        .get(&format!("/api/v1/posts/{reply}"), None)
        .await
        .json();
    assert_eq!(view["ancestors"][0]["deleted"], true);
    assert_eq!(view["ancestors"][0]["body"], "");
    // It's gone from the author's profile and can't be replied to.
    assert!(ids(&app.get("/api/v1/users/ada/posts", None).await.json()).is_empty());
    let response = post(
        &app,
        &bob,
        json!({ "reply_to": parent, "posts": [{ "body": "hi" }] }),
    )
    .await;
    assert_eq!(response.status, StatusCode::CONFLICT);

    // Once the last reply goes, the tombstone goes too.
    let response = app
        .json(
            Method::DELETE,
            &format!("/api/v1/posts/{reply}"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::NO_CONTENT);
    assert_eq!(
        app.get(&format!("/api/v1/posts/{parent}"), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn image_posts() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;

    let upload = app
        .upload("/api/v1/media", &ada, &sample_png(3000, 2000))
        .await;
    assert_eq!(upload.status, StatusCode::CREATED, "{:?}", upload.json());
    let media = upload.json();
    assert_eq!(
        (media["width"].as_u64(), media["height"].as_u64()),
        (Some(2048), Some(1365))
    );
    assert!(!media["blurhash"].as_str().expect("blurhash").is_empty());
    let media_id = media["id"].as_str().expect("id").to_owned();

    // Someone else can't attach it.
    let response = post(
        &app,
        &bob,
        json!({ "posts": [{ "body": "", "media": [{ "id": media_id }] }] }),
    )
    .await;
    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(response.error_fields(), vec!["media"]);

    // An image-only post, with a description.
    let response = post(
        &app,
        &ada,
        json!({ "posts": [{ "body": "", "media": [{ "id": media_id, "alt": "A gradient" }] }] }),
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "{:?}",
        response.json()
    );
    let created = &response.json()["posts"][0];
    assert_eq!(created["media"][0]["alt"], "A gradient");
    let feed_url = created["media"][0]["feed_url"]
        .as_str()
        .expect("url")
        .to_owned();
    let image = app.get(&feed_url, None).await;
    assert_eq!(image.status, StatusCode::OK);
    assert_eq!(&image.body[8..12], b"WEBP");

    // It can't be attached twice, and it's on the Media tab.
    let response = post(
        &app,
        &ada,
        json!({ "posts": [{ "body": "again", "media": [{ "id": media_id }] }] }),
    )
    .await;
    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    let page = app
        .get("/api/v1/users/ada/posts?tab=media", None)
        .await
        .json();
    assert_eq!(page["items"].as_array().map(Vec::len), Some(1));

    // Deleting the post deletes the files.
    let id = created["id"].as_str().expect("id");
    app.json(
        Method::DELETE,
        &format!("/api/v1/posts/{id}"),
        Some(&ada),
        None,
    )
    .await;
    assert_eq!(app.get(&feed_url, None).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn timelines_page_with_a_cursor() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let mut all = Vec::new();
    for n in 0..5 {
        all.push(publish(&app, &ada, &format!("post {n}"), None).await);
    }
    all.reverse();

    let first = app
        .get("/api/v1/feed/latest?limit=2", Some(&ada))
        .await
        .json();
    assert_eq!(ids(&first), all[0..2]);
    let cursor = first["next_cursor"].as_str().expect("cursor");
    let second = app
        .get(
            &format!("/api/v1/feed/latest?limit=2&cursor={cursor}"),
            Some(&ada),
        )
        .await
        .json();
    assert_eq!(ids(&second), all[2..4]);
    let cursor = second["next_cursor"].as_str().expect("cursor");

    // Profile timelines take the same paging parameters alongside `tab`.
    let profile_page = app
        .get("/api/v1/users/ada/posts?tab=posts&limit=2", None)
        .await;
    assert_eq!(
        profile_page.status,
        StatusCode::OK,
        "{:?}",
        profile_page.json()
    );
    assert_eq!(ids(&profile_page.json()), all[0..2]);
    let bad = app.get("/api/v1/feed/latest?limit=lots", None).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json()["error"]["code"], "bad_request");

    let last = app
        .get(
            &format!("/api/v1/feed/latest?limit=2&cursor={cursor}"),
            Some(&ada),
        )
        .await
        .json();
    assert_eq!(ids(&last), all[4..5]);
    assert!(last["next_cursor"].is_null());
}

#[tokio::test]
async fn writing_requires_login() {
    let app = TestApp::new().await;
    let response = app
        .json(
            Method::POST,
            "/api/v1/posts",
            None,
            Some(json!({ "posts": [{ "body": "hi" }] })),
        )
        .await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        app.get("/api/v1/feed/following", None).await.status,
        StatusCode::UNAUTHORIZED
    );
}
