mod common;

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

fn post_bodies(results: &Value) -> Vec<String> {
    results["posts"]
        .as_array()
        .expect("posts")
        .iter()
        .map(|post| post["body"].as_str().expect("body").to_owned())
        .collect()
}

fn usernames(results: &Value, key: &str) -> Vec<String> {
    results[key]
        .as_array()
        .expect("list")
        .iter()
        .map(|item| {
            item.get("profile").unwrap_or(item)["username"]
                .as_str()
                .expect("username")
                .to_owned()
        })
        .collect()
}

#[tokio::test]
async fn searches_posts_and_people_as_you_type() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let grace = app.signup("grace").await;
    publish(&app, &ada, "Notes on the analytical engine").await;
    // Indexing catches up from a fresh (rebuilt) index, then from the log.
    app.index().await;
    publish(&app, &grace, "Compilers are fun, and so is the engine room").await;
    publish(&app, &grace, "Nanoseconds explained with wire").await;
    app.index().await;

    let search = |q: &str, kind: &str| {
        let uri = format!("/api/v1/search?q={q}&type={kind}");
        let app = &app;
        async move {
            let response = app.get(&uri, None).await;
            assert_eq!(response.status, StatusCode::OK);
            response.json()
        }
    };
    // Latest first; a typo ("engne") and a prefix ("nanosec") both match.
    assert_eq!(
        post_bodies(&search("engne%20", "latest").await),
        [
            "Compilers are fun, and so is the engine room",
            "Notes on the analytical engine"
        ]
    );
    assert_eq!(
        post_bodies(&search("nanosec", "top").await),
        ["Nanoseconds explained with wire"]
    );
    assert_eq!(
        usernames(&search("gra", "people").await, "people"),
        ["grace"]
    );
    assert!(post_bodies(&search("", "top").await).is_empty());

    // Paging by offset.
    let first = app
        .get("/api/v1/search?q=engine&type=latest&limit=1", None)
        .await
        .json();
    assert_eq!(post_bodies(&first).len(), 1);
    let cursor = first["next_cursor"].as_str().expect("cursor").to_owned();
    let second = app
        .get(
            &format!("/api/v1/search?q=engine&type=latest&limit=1&cursor={cursor}"),
            None,
        )
        .await
        .json();
    assert_eq!(post_bodies(&second), ["Notes on the analytical engine"]);
    assert!(second["next_cursor"].is_null());

    // Profile edits are searchable once indexed.
    let response = app
        .json(
            Method::PATCH,
            "/api/v1/users/me",
            Some(&ada),
            Some(json!({ "display_name": "Countess Lovelace", "bio": "", "location": "", "website": "" })),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json());
    app.index().await;
    assert_eq!(
        usernames(&search("countess", "people").await, "people"),
        ["ada"]
    );

    // Suggestions while typing.
    let suggest = app.get("/api/v1/search/suggest?q=gr", None).await.json();
    assert_eq!(usernames(&suggest, "people"), ["grace"]);
}

#[tokio::test]
async fn search_hides_deleted_posts_and_blocked_people() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let deleted = publish(&app, &ada, "Ephemeral thoughts").await;
    publish(&app, &bob, "Bob's ephemeral take").await;
    app.index().await;

    // Deleted: gone at once (filtered on load), and from the index soon after.
    let response = app
        .json(
            Method::DELETE,
            &format!("/api/v1/posts/{deleted}"),
            Some(&ada),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::NO_CONTENT);
    let results = app.get("/api/v1/search?q=ephemeral", None).await.json();
    assert_eq!(post_bodies(&results), ["Bob's ephemeral take"]);
    app.index().await;
    assert_eq!(app.state.discovery().search().counts().0, 1);

    // Blocks hide both posts and accounts.
    let response = app
        .json(Method::POST, "/api/v1/users/bob/block", Some(&ada), None)
        .await;
    assert_eq!(response.status, StatusCode::OK);
    let results = app
        .get("/api/v1/search?q=ephemeral", Some(&ada))
        .await
        .json();
    assert!(post_bodies(&results).is_empty());
    let results = app
        .get("/api/v1/search?q=bob&type=people", Some(&ada))
        .await
        .json();
    assert!(usernames(&results, "people").is_empty());
}

#[tokio::test]
async fn hashtags_have_timelines_counts_and_autocomplete() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    publish(&app, &ada, "Fresh loaf #Baking #sourdough").await;
    let second = publish(&app, &ada, "Again! #baking").await;
    publish(&app, &ada, "Not a tag: #123 or a#b").await;

    let tag = app.get("/api/v1/hashtags/%23Baking", None).await.json();
    assert_eq!(tag, json!({ "tag": "baking", "post_count": 2 }));
    let timeline = app.get("/api/v1/hashtags/baking/posts", None).await.json();
    let bodies: Vec<&str> = timeline["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["post"]["body"].as_str().expect("body"))
        .collect();
    assert_eq!(bodies, ["Again! #baking", "Fresh loaf #Baking #sourdough"]);

    let complete = app.get("/api/v1/hashtags?q=%23ba", None).await.json();
    assert_eq!(
        complete["items"],
        json!([{ "tag": "baking", "post_count": 2 }])
    );
    let complete = app.get("/api/v1/hashtags?q=1", None).await.json();
    assert_eq!(complete["items"], json!([]));
    // '#' in the search box suggests hashtags only.
    let suggest = app.get("/api/v1/search/suggest?q=%23s", None).await.json();
    assert_eq!(suggest["hashtags"][0]["tag"], "sourdough");
    assert_eq!(suggest["people"], json!([]));

    // Deleting a post takes it off its hashtags.
    app.json(
        Method::DELETE,
        &format!("/api/v1/posts/{second}"),
        Some(&ada),
        None,
    )
    .await;
    let tag = app.get("/api/v1/hashtags/baking", None).await.json();
    assert_eq!(tag["post_count"], 1);
}

#[tokio::test]
async fn backfills_hashtags_of_older_posts() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    publish(&app, &ada, "Old post about #history").await;
    // Pretend it was written before hashtags were recorded.
    let db = app.state.db();
    for sql in [
        "DELETE FROM post_hashtags",
        "DELETE FROM hashtags",
        "UPDATE maintenance_tasks SET done_at = NULL",
    ] {
        db.execute_on_writer(sql).await.expect("sql");
    }
    assert_eq!(
        app.get("/api/v1/hashtags/history", None).await.json()["post_count"],
        0
    );

    althing_api::discovery::run_pending_tasks(&app.state)
        .await
        .expect("backfill");
    assert_eq!(
        app.get("/api/v1/hashtags/history", None).await.json()["post_count"],
        1
    );
    let discovery = app.state.db().discovery();
    assert!(
        !discovery
            .task_pending("backfill_hashtags")
            .await
            .expect("task")
    );
}

#[tokio::test]
async fn trends_and_who_to_follow_come_from_the_snapshot() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cy = app.signup("cyd").await;
    app.signup("dee").await;

    // Before any snapshot: nothing, but no error.
    let trends = app.get("/api/v1/trends", None).await.json();
    assert_eq!(trends, json!({ "items": [], "as_of": null }));

    for (who, text) in [
        (&ada, "Look up! #eclipse"),
        (&bob, "Totality #eclipse"),
        (&bob, "Still dark #eclipse"),
        (&cy, "Just me #mytag"),
    ] {
        publish(&app, who, text).await;
    }
    // ada → bob → cy, dee. dee is also followed by cy.
    follow(&app, &ada, "bob").await;
    follow(&app, &bob, "cyd").await;
    follow(&app, &bob, "dee").await;
    follow(&app, &cy, "dee").await;
    app.snapshot().await;

    let trends = app.get("/api/v1/trends", None).await.json();
    assert!(trends["as_of"].is_number());
    assert_eq!(
        trends["items"],
        json!([
            { "tag": "eclipse", "posts_today": 3, "post_count": 3, "rising": true },
            { "tag": "mytag", "posts_today": 1, "post_count": 1, "rising": false },
        ])
    );

    let suggestions = app
        .get("/api/v1/suggestions/accounts?limit=5", Some(&ada))
        .await
        .json();
    let items = suggestions["items"].as_array().expect("items");
    let names: Vec<&str> = items
        .iter()
        .map(|i| i["profile"]["username"].as_str().expect("username"))
        .collect();
    // Accounts bob (whom ada follows) follows; never ada or bob.
    assert!(
        names.contains(&"cyd") && names.contains(&"dee"),
        "{names:?}"
    );
    assert!(!names.contains(&"ada") && !names.contains(&"bob"));
    assert_eq!(items[0]["mutuals"], 1);
    assert_eq!(items[0]["followed_by"]["username"], "bob");

    // Following someone takes them off the list at once (before the next snapshot).
    follow(&app, &ada, "cyd").await;
    let suggestions = app
        .get("/api/v1/suggestions/accounts?limit=5", Some(&ada))
        .await
        .json();
    let names: Vec<&str> = suggestions["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|i| i["profile"]["username"].as_str().expect("username"))
        .collect();
    assert_eq!(names, ["dee"]);

    assert_eq!(
        app.get("/api/v1/suggestions/accounts", None).await.status,
        StatusCode::UNAUTHORIZED
    );
}
