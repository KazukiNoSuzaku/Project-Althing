mod common;

use std::collections::HashSet;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::{Value, json};

async fn publish(app: &TestApp, cookie: &str, text: &str) -> String {
    let response = app
        .json(
            Method::POST,
            "/api/v1/posts",
            Some(cookie),
            Some(json!({ "posts": [{ "body": text }] })),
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

async fn act(app: &TestApp, method: Method, cookie: &str, uri: &str) {
    let response = app.json(method, uri, Some(cookie), None).await;
    assert!(response.status.is_success(), "{uri}: {:?}", response.json());
}

async fn like(app: &TestApp, cookie: &str, id: &str) {
    act(
        app,
        Method::POST,
        cookie,
        &format!("/api/v1/posts/{id}/like"),
    )
    .await;
}

async fn follow(app: &TestApp, cookie: &str, username: &str) {
    act(
        app,
        Method::POST,
        cookie,
        &format!("/api/v1/users/{username}/follow"),
    )
    .await;
}

async fn for_you(app: &TestApp, cookie: &str, cursor: Option<&str>, limit: u32) -> Value {
    let uri = match cursor {
        Some(cursor) => format!("/api/v1/feed/for-you?limit={limit}&cursor={cursor}"),
        None => format!("/api/v1/feed/for-you?limit={limit}"),
    };
    let response = app.get(&uri, Some(cookie)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json());
    response.json()
}

fn bodies(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["post"]["body"].as_str().expect("body").to_owned())
        .collect()
}

fn reason_of<'a>(page: &'a Value, body: &str) -> &'a Value {
    &page["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["post"]["body"] == body)
        .unwrap_or_else(|| panic!("{body:?} not in the feed: {:?}", bodies(page)))["reason"]
}

#[tokio::test]
async fn mixes_your_network_with_what_it_likes_and_whats_popular() {
    let app = TestApp::new().await;
    let vic = app.signup("vic").await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cyd = app.signup("cyd").await;
    let dee = app.signup("dee").await;
    follow(&app, &vic, "ada").await;

    publish(&app, &ada, "From someone you follow").await;
    let liked_by_ada = publish(&app, &bob, "Something ada liked").await;
    like(&app, &ada, &liked_by_ada).await;
    let popular = publish(&app, &cyd, "Everyone likes this").await;
    for fan in [&bob, &dee] {
        like(&app, fan, &popular).await;
    }
    publish(&app, &vic, "My own post").await;
    let seen = publish(&app, &dee, "Vic already liked this").await;
    like(&app, &vic, &seen).await;
    let reply = app
        .json(
            Method::POST,
            "/api/v1/posts",
            Some(&ada),
            Some(json!({ "posts": [{ "body": "A reply" }], "reply_to": popular })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED);

    let page = for_you(&app, &vic, None, 20).await;
    let got: HashSet<String> = bodies(&page).into_iter().collect();
    let want: HashSet<String> = [
        "From someone you follow",
        "Something ada liked",
        "Everyone likes this",
    ]
    .map(str::to_owned)
    .into();
    assert_eq!(
        got, want,
        "own, already-liked posts and replies are left out"
    );

    assert!(reason_of(&page, "From someone you follow").is_null());
    let liked = reason_of(&page, "Something ada liked");
    assert_eq!(liked["kind"], "liked_by");
    assert_eq!(liked["username"], "ada");
    assert_eq!(reason_of(&page, "Everyone likes this")["kind"], "popular");
    assert!(page["next_cursor"].is_null());
}

#[tokio::test]
async fn learns_topics_from_what_you_like() {
    let app = TestApp::new().await;
    let vic = app.signup("vic").await;
    let ada = app.signup("ada").await;
    let eve = app.signup("eve").await;
    for text in ["Ownership clicked today #rust", "Borrowck tips #rust"] {
        let id = publish(&app, &ada, text).await;
        like(&app, &vic, &id).await;
    }
    // Interests come from the analytics snapshot.
    app.snapshot().await;

    publish(&app, &eve, "Lifetimes, explained #rust").await;
    publish(&app, &eve, "My sourdough #baking").await;
    let page = for_you(&app, &vic, None, 20).await;
    let topical = reason_of(&page, "Lifetimes, explained #rust");
    assert_eq!(topical["kind"], "topic");
    assert_eq!(topical["tag"], "rust");
    assert_eq!(reason_of(&page, "My sourdough #baking")["kind"], "popular");
    assert_eq!(
        bodies(&page)[0],
        "Lifetimes, explained #rust",
        "a post on your topic outranks one that isn't"
    );
}

#[tokio::test]
async fn pages_through_a_stable_session() {
    let app = TestApp::new().await;
    let vic = app.signup("vic").await;
    let authors = [
        app.signup("ada").await,
        app.signup("bob").await,
        app.signup("cyd").await,
    ];
    for name in ["ada", "bob", "cyd"] {
        follow(&app, &vic, name).await;
    }
    for i in 0..25 {
        publish(&app, &authors[i % 3], &format!("post {i}")).await;
    }

    let first = for_you(&app, &vic, None, 10).await;
    let cursor = first["next_cursor"].as_str().expect("cursor").to_owned();
    assert!(cursor.ends_with(":10"));

    // New posts don't shuffle the session being scrolled.
    publish(&app, &authors[0], "brand new").await;

    let second = for_you(&app, &vic, Some(&cursor), 10).await;
    let cursor = second["next_cursor"].as_str().expect("cursor").to_owned();
    let third = for_you(&app, &vic, Some(&cursor), 10).await;
    assert!(third["next_cursor"].is_null());

    let mut seen = HashSet::new();
    for page in [&first, &second, &third] {
        for body in bodies(page) {
            assert!(seen.insert(body.clone()), "{body} shown twice");
        }
    }
    assert_eq!(seen.len(), 25);
    assert!(!seen.contains("brand new"));

    // The same author never shows twice in a row.
    let authors_in_order: Vec<String> = [&first, &second, &third]
        .iter()
        .flat_map(|page| page["items"].as_array().expect("items").clone())
        .map(|item| {
            item["post"]["author"]["username"]
                .as_str()
                .expect("author")
                .to_owned()
        })
        .collect();
    for pair in authors_in_order.windows(2) {
        assert_ne!(pair[0], pair[1], "{authors_in_order:?}");
    }

    // Refreshing ranks again and picks up the new post.
    let refreshed = for_you(&app, &vic, None, 50).await;
    assert!(bodies(&refreshed).contains(&"brand new".to_owned()));

    // A cursor from a session that was just replaced (a client refetching
    // its loaded pages) carries on in the new one, so the pages fit.
    let stale = for_you(&app, &vic, Some(&cursor), 10).await;
    assert_eq!(bodies(&stale), bodies(&refreshed)[20..].to_vec());
}

#[tokio::test]
async fn drops_blocked_and_deleted_posts() {
    let app = TestApp::new().await;
    let vic = app.signup("vic").await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    publish(&app, &ada, "ada was here").await;
    let doomed = publish(&app, &bob, "soon deleted").await;
    publish(&app, &bob, "bob stays").await;

    let first = for_you(&app, &vic, None, 1).await;
    let cursor = first["next_cursor"].as_str().expect("cursor").to_owned();

    // Deleted after ranking: skipped when the page is loaded.
    act(
        &app,
        Method::DELETE,
        &bob,
        &format!("/api/v1/posts/{doomed}"),
    )
    .await;
    let rest = for_you(&app, &vic, Some(&cursor), 10).await;
    let mut all = bodies(&first);
    all.extend(bodies(&rest));
    assert!(!all.contains(&"soon deleted".to_owned()), "{all:?}");
    assert!(all.contains(&"bob stays".to_owned()));

    // Blocked: left out of the next session.
    act(&app, Method::POST, &vic, "/api/v1/users/ada/block").await;
    let page = for_you(&app, &vic, None, 10).await;
    assert_eq!(bodies(&page), ["bob stays"]);
}
