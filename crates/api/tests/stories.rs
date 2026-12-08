mod common;

use althing_domain::{
    story::{MAX_ACTIVE_STORIES, STORY_LIFETIME_MS},
    time::now_ms,
};
use axum::http::{Method, StatusCode};
use common::{TestApp, sample_png};
use serde_json::Value;

async fn post_story(app: &TestApp, cookie: &str, caption: &str) -> Value {
    let response = app
        .upload_with(
            "/api/v1/stories",
            cookie,
            &sample_png(90, 160),
            &[("caption", caption)],
        )
        .await;
    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "{:?}",
        response.json()
    );
    response.json()
}

async fn follow(app: &TestApp, cookie: &str, username: &str) {
    let response = app
        .json(
            Method::POST,
            &format!("/api/v1/users/{username}/follow"),
            Some(cookie),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);
}

/// `(username, all_seen)` for each group in the tray, in order.
async fn tray(app: &TestApp, cookie: &str) -> Vec<(String, bool)> {
    let response = app.get("/api/v1/stories", Some(cookie)).await;
    assert_eq!(response.status, StatusCode::OK);
    response.json()["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|group| {
            (
                group["author"]["username"]
                    .as_str()
                    .expect("username")
                    .to_owned(),
                group["all_seen"].as_bool().expect("all_seen"),
            )
        })
        .collect()
}

fn file_of(app: &TestApp, story: &Value) -> std::path::PathBuf {
    let url = story["image_url"].as_str().expect("image_url");
    app.media_dir.join(url.trim_start_matches("/media/"))
}

#[tokio::test]
async fn posts_a_story_and_sees_who_watched() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cyd = app.signup("cyd").await;
    follow(&app, &bob, "ada").await;

    let group = post_story(&app, &ada, "  Sunrise over the bay  ").await;
    let story = &group["stories"][0];
    assert_eq!(group["author"]["username"], "ada");
    assert_eq!(story["caption"], "Sunrise over the bay");
    assert_eq!(story["view_count"], 0);
    assert_eq!(story["seen"], true, "your own stories count as seen");
    let expires = story["expires_at"].as_i64().expect("expires_at");
    let created = story["created_at"].as_i64().expect("created_at");
    assert_eq!(expires - created, STORY_LIFETIME_MS);
    assert!(file_of(&app, story).exists());
    let id = story["id"].as_str().expect("id");

    // A follower sees it in their tray, unseen; others don't.
    assert_eq!(tray(&app, &bob).await, [("ada".to_owned(), false)]);
    assert!(tray(&app, &cyd).await.is_empty());
    // ...but anyone can open it from the profile.
    let from_profile = app.get("/api/v1/users/ada/stories", Some(&cyd)).await;
    assert_eq!(from_profile.json()["stories"][0]["id"], id);
    assert!(
        app.get("/api/v1/users/bob/stories", Some(&cyd))
            .await
            .json()
            .is_null()
    );

    // Watching it marks it seen; watching twice counts once.
    for _ in 0..2 {
        let view = app
            .json(
                Method::POST,
                &format!("/api/v1/stories/{id}/view"),
                Some(&bob),
                None,
            )
            .await;
        assert_eq!(view.status, StatusCode::NO_CONTENT);
    }
    // The author's own view doesn't count.
    app.json(
        Method::POST,
        &format!("/api/v1/stories/{id}/view"),
        Some(&ada),
        None,
    )
    .await;
    assert_eq!(tray(&app, &bob).await, [("ada".to_owned(), true)]);

    let viewers = app
        .get(&format!("/api/v1/stories/{id}/viewers"), Some(&ada))
        .await;
    assert_eq!(viewers.status, StatusCode::OK);
    let items = viewers.json()["items"].as_array().expect("items").clone();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["user"]["username"], "bob");
    let own = app.get("/api/v1/users/ada/stories", Some(&ada)).await;
    assert_eq!(own.json()["stories"][0]["view_count"], 1);

    // Only the author can see the viewer list, or delete.
    let snooping = app
        .get(&format!("/api/v1/stories/{id}/viewers"), Some(&bob))
        .await;
    assert_eq!(snooping.status, StatusCode::NOT_FOUND);
    let not_yours = app
        .json(
            Method::DELETE,
            &format!("/api/v1/stories/{id}"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(not_yours.status, StatusCode::NOT_FOUND);

    let deleted = app
        .json(
            Method::DELETE,
            &format!("/api/v1/stories/{id}"),
            Some(&ada),
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert!(!file_of(&app, story).exists());
    assert!(tray(&app, &bob).await.is_empty());
    let gone = app
        .json(
            Method::POST,
            &format!("/api/v1/stories/{id}/view"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn tray_puts_yours_first_then_unseen_then_seen() {
    let app = TestApp::new().await;
    let me = app.signup("meg").await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cyd = app.signup("cyd").await;
    for name in ["ada", "bob", "cyd"] {
        follow(&app, &me, name).await;
    }

    let ada_story = post_story(&app, &ada, "").await;
    post_story(&app, &bob, "").await;
    post_story(&app, &cyd, "").await;
    post_story(&app, &me, "mine").await;

    // Newest first while nothing's been seen.
    let names = |tray: Vec<(String, bool)>| tray.into_iter().map(|(n, _)| n).collect::<Vec<_>>();
    assert_eq!(names(tray(&app, &me).await), ["meg", "cyd", "bob", "ada"]);

    // Seeing cyd's story moves them behind the unseen ones.
    let cyd_story = app.get("/api/v1/users/cyd/stories", Some(&me)).await.json();
    let id = cyd_story["stories"][0]["id"].as_str().expect("id");
    app.json(
        Method::POST,
        &format!("/api/v1/stories/{id}/view"),
        Some(&me),
        None,
    )
    .await;
    assert_eq!(
        tray(&app, &me).await,
        [
            ("meg".to_owned(), true),
            ("bob".to_owned(), false),
            ("ada".to_owned(), false),
            ("cyd".to_owned(), true),
        ]
    );

    // A new story from ada makes her group unseen-and-newest; the group
    // holds both stories, oldest first (the order they play in).
    post_story(&app, &ada, "second").await;
    let tray_json = app.get("/api/v1/stories", Some(&me)).await.json();
    let first_other = &tray_json["items"][1];
    assert_eq!(first_other["author"]["username"], "ada");
    let stories = first_other["stories"].as_array().expect("stories");
    assert_eq!(stories.len(), 2);
    assert_eq!(stories[0]["id"], ada_story["stories"][0]["id"]);
    assert_eq!(stories[1]["caption"], "second");
}

#[tokio::test]
async fn stories_expire_after_a_day() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    follow(&app, &bob, "ada").await;
    let group = post_story(&app, &ada, "fleeting").await;
    let story = &group["stories"][0];
    let file = file_of(&app, story);

    // The expiry job leaves live stories alone...
    althing_api::expire_stories(&app.state, now_ms()).await;
    assert_eq!(tray(&app, &bob).await.len(), 1);
    assert!(file.exists());

    // ...and deletes them (rows and files) once their day is up.
    althing_api::expire_stories(&app.state, now_ms() + STORY_LIFETIME_MS + 1).await;
    assert!(tray(&app, &bob).await.is_empty());
    assert!(!file.exists());
    let viewers = app
        .get(
            &format!(
                "/api/v1/stories/{}/viewers",
                story["id"].as_str().expect("id")
            ),
            Some(&ada),
        )
        .await;
    assert_eq!(viewers.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn blocks_hide_stories_both_ways() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    follow(&app, &bob, "ada").await;
    let group = post_story(&app, &ada, "").await;
    let id = group["stories"][0]["id"].as_str().expect("id").to_owned();

    let block = app
        .json(Method::POST, "/api/v1/users/bob/block", Some(&ada), None)
        .await;
    assert!(block.status.is_success(), "{:?}", block.json());

    assert!(tray(&app, &bob).await.is_empty());
    assert!(
        app.get("/api/v1/users/ada/stories", Some(&bob))
            .await
            .json()
            .is_null()
    );
    let view = app
        .json(
            Method::POST,
            &format!("/api/v1/stories/{id}/view"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(view.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn rejects_bad_stories() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;

    let long = "x".repeat(201);
    let too_long = app
        .upload_with(
            "/api/v1/stories",
            &ada,
            &sample_png(20, 20),
            &[("caption", &long)],
        )
        .await;
    assert_eq!(too_long.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(too_long.error_fields(), ["caption"]);

    let not_an_image = app.upload("/api/v1/stories", &ada, b"hello").await;
    assert!(not_an_image.status.is_client_error());

    for _ in 0..MAX_ACTIVE_STORIES {
        app.upload("/api/v1/stories", &ada, &sample_png(8, 8)).await;
    }
    let one_more = app.upload("/api/v1/stories", &ada, &sample_png(8, 8)).await;
    assert_eq!(one_more.status, StatusCode::CONFLICT);
    // The rejected upload left no file behind.
    let files = std::fs::read_dir(app.media_dir.join("stories"))
        .expect("stories dir")
        .count();
    assert_eq!(files, MAX_ACTIVE_STORIES as usize);
}
