mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, TestResponse};
use serde_json::{Value, json};

async fn create(app: &TestApp, cookie: &str, body: Value) -> TestResponse {
    app.json(Method::POST, "/api/v1/posts", Some(cookie), Some(body))
        .await
}

async fn publish(app: &TestApp, cookie: &str, text: &str) -> String {
    let response = create(app, cookie, json!({ "posts": [{ "body": text }] })).await;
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

async fn act(app: &TestApp, method: Method, cookie: &str, uri: &str) -> Value {
    let response = app.json(method, uri, Some(cookie), None).await;
    assert!(response.status.is_success(), "{uri}: {:?}", response.json());
    response.json()
}

async fn feed(app: &TestApp, cookie: &str, uri: &str) -> Vec<String> {
    let response = app.get(uri, Some(cookie)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json());
    response.json()["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["post"]["body"].as_str().expect("body").to_owned())
        .collect()
}

#[tokio::test]
async fn muting_hides_posts_and_notifications_quietly() {
    let app = TestApp::new().await;
    let vic = app.signup("vic").await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    for name in ["ada", "bob"] {
        act(
            &app,
            Method::POST,
            &vic,
            &format!("/api/v1/users/{name}/follow"),
        )
        .await;
    }
    publish(&app, &ada, "from ada").await;
    publish(&app, &bob, "from bob").await;
    let mine = publish(&app, &vic, "vic's post").await;

    let profile = act(&app, Method::POST, &vic, "/api/v1/users/ada/mute").await;
    assert_eq!(profile["viewer"]["muting"], true);
    assert_eq!(
        profile["viewer"]["following"], true,
        "muting keeps the follow"
    );
    // Ada can't tell.
    let theirs = app.get("/api/v1/users/vic", Some(&ada)).await.json();
    assert!(theirs["viewer"].get("muting").is_none_or(|m| m == false));

    let following = feed(&app, &vic, "/api/v1/feed/following").await;
    assert!(!following.contains(&"from ada".to_owned()), "{following:?}");
    assert!(following.contains(&"from bob".to_owned()));
    // Her profile still shows her posts: visiting it is asking to see them.
    let profile_posts = feed(&app, &vic, "/api/v1/users/ada/posts").await;
    assert_eq!(profile_posts, ["from ada"]);

    // Her likes don't notify; bob's do.
    act(
        &app,
        Method::POST,
        &ada,
        &format!("/api/v1/posts/{mine}/like"),
    )
    .await;
    act(
        &app,
        Method::POST,
        &bob,
        &format!("/api/v1/posts/{mine}/like"),
    )
    .await;
    app.dispatch().await;
    let notifications = app.get("/api/v1/notifications", Some(&vic)).await.json();
    let actors: Vec<String> = notifications["items"]
        .as_array()
        .expect("items")
        .iter()
        .flat_map(|n| n["actors"].as_array().expect("actors").clone())
        .map(|a| a["username"].as_str().expect("username").to_owned())
        .collect();
    assert_eq!(actors, ["bob"]);

    let muted = app.get("/api/v1/users/me/muted", Some(&vic)).await.json();
    assert_eq!(muted["items"][0]["profile"]["username"], "ada");

    act(&app, Method::DELETE, &vic, "/api/v1/users/ada/mute").await;
    let following = feed(&app, &vic, "/api/v1/feed/following").await;
    assert!(following.contains(&"from ada".to_owned()));
}

#[tokio::test]
async fn muted_words_hide_matching_posts_from_feeds() {
    let app = TestApp::new().await;
    let vic = app.signup("vic").await;
    let ada = app.signup("ada").await;
    act(&app, Method::POST, &vic, "/api/v1/users/ada/follow").await;
    publish(&app, &ada, "I love Rust!").await;
    publish(&app, &ada, "Trust the process").await;
    publish(&app, &ada, "Morning #rust tips").await;

    let added = app
        .json(
            Method::POST,
            "/api/v1/settings/muted-words",
            Some(&vic),
            Some(json!({ "word": "  #Rust " })),
        )
        .await;
    assert_eq!(added.status, StatusCode::CREATED);
    assert_eq!(added.json()["items"][0]["word"], "rust");

    assert_eq!(
        feed(&app, &vic, "/api/v1/feed/following").await,
        ["Trust the process"]
    );
    assert_eq!(
        feed(&app, &vic, "/api/v1/feed/latest").await,
        ["Trust the process"]
    );

    let empty = app
        .json(
            Method::POST,
            "/api/v1/settings/muted-words",
            Some(&vic),
            Some(json!({ "word": "  " })),
        )
        .await;
    assert_eq!(empty.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(empty.error_fields(), ["word"]);

    act(
        &app,
        Method::DELETE,
        &vic,
        "/api/v1/settings/muted-words/rust",
    )
    .await;
    assert_eq!(feed(&app, &vic, "/api/v1/feed/following").await.len(), 3);
    let words = app
        .get("/api/v1/settings/muted-words", Some(&vic))
        .await
        .json();
    assert_eq!(words["items"].as_array().expect("items").len(), 0);
}

#[tokio::test]
async fn authors_choose_who_can_reply() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cyd = app.signup("cyd").await;
    act(&app, Method::POST, &ada, "/api/v1/users/bob/follow").await;

    let created = create(
        &app,
        &ada,
        json!({ "posts": [{ "body": "Only people I follow" }], "reply_policy": "following" }),
    )
    .await;
    assert_eq!(created.json()["posts"][0]["reply_policy"], "following");
    let root = created.json()["posts"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned();

    let reply = |cookie: String, to: String| {
        let app = &app;
        async move {
            create(
                app,
                &cookie,
                json!({ "posts": [{ "body": "a reply" }], "reply_to": to }),
            )
            .await
        }
    };
    let can_reply = |cookie: String, id: String| {
        let app = &app;
        async move {
            app.get(&format!("/api/v1/posts/{id}"), Some(&cookie))
                .await
                .json()["post"]["can_reply"]
                .clone()
        }
    };

    assert_eq!(can_reply(bob.clone(), root.clone()).await, true);
    assert_eq!(can_reply(cyd.clone(), root.clone()).await, false);
    let from_bob = reply(bob.clone(), root.clone()).await;
    assert_eq!(from_bob.status, StatusCode::CREATED);
    let refused = reply(cyd.clone(), root.clone()).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert!(
        refused.json()["error"]["message"]
            .as_str()
            .expect("message")
            .contains("limited who can reply")
    );

    // Replies inherit the conversation's policy.
    let bobs_reply = from_bob.json()["posts"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    assert_eq!(from_bob.json()["posts"][0]["reply_policy"], "following");
    assert_eq!(
        reply(cyd.clone(), bobs_reply).await.status,
        StatusCode::FORBIDDEN
    );
    // The author can always reply.
    assert_eq!(reply(ada.clone(), root).await.status, StatusCode::CREATED);

    // Only people mentioned.
    let created = create(
        &app,
        &ada,
        json!({ "posts": [{ "body": "Question for @cyd" }], "reply_policy": "mentioned" }),
    )
    .await;
    let asked = created.json()["posts"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    assert_eq!(reply(cyd, asked.clone()).await.status, StatusCode::CREATED);
    assert_eq!(reply(bob, asked).await.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn reports_posts_and_accounts() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let post = publish(&app, &bob, "buy followers now").await;
    let own = publish(&app, &ada, "my own").await;

    let report = |body: Value| {
        let app = &app;
        let ada = ada.clone();
        async move {
            app.json(Method::POST, "/api/v1/reports", Some(&ada), Some(body))
                .await
        }
    };
    let filed = report(json!({ "kind": "post", "id": post, "reason": "spam" })).await;
    assert_eq!(filed.status, StatusCode::NO_CONTENT);
    // Again: same report, updated.
    let again =
        report(json!({ "kind": "post", "id": post, "reason": "harassment", "details": "x" })).await;
    assert_eq!(again.status, StatusCode::NO_CONTENT);
    let account = report(json!({ "kind": "user", "id": "BOB", "reason": "impersonation" })).await;
    assert_eq!(account.status, StatusCode::NO_CONTENT);
    assert_eq!(
        app.state.db().safety().open_reports().await.expect("count"),
        2
    );

    let own = report(json!({ "kind": "post", "id": own, "reason": "spam" })).await;
    assert_eq!(own.status, StatusCode::BAD_REQUEST);
    let missing = report(json!({ "kind": "user", "id": "nobody", "reason": "spam" })).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    let bad_reason = report(json!({ "kind": "user", "id": "bob", "reason": "boring" })).await;
    assert_eq!(bad_reason.status, StatusCode::BAD_REQUEST);
    let long = report(
        json!({ "kind": "user", "id": "bob", "reason": "other", "details": "x".repeat(501) }),
    )
    .await;
    assert_eq!(long.error_fields(), ["details"]);
}

#[tokio::test]
async fn retrying_a_publish_posts_once() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let body = json!({
        "posts": [{ "body": "one" }, { "body": "two" }],
        "client_id": "draft-123",
    });
    let first = create(&app, &ada, body.clone()).await;
    let retry = create(&app, &ada, body).await;
    assert_eq!(first.status, StatusCode::CREATED);
    assert_eq!(retry.status, StatusCode::CREATED);
    let ids = |r: &TestResponse| -> Vec<Value> {
        r.json()["posts"]
            .as_array()
            .expect("posts")
            .iter()
            .map(|p| p["id"].clone())
            .collect()
    };
    assert_eq!(ids(&first), ids(&retry));
    assert_eq!(ids(&first).len(), 2);
    let profile = app.get("/api/v1/users/ada", Some(&ada)).await.json();
    assert_eq!(profile["posts_count"], 2);

    let bad = create(
        &app,
        &ada,
        json!({ "posts": [{ "body": "x" }], "client_id": "no spaces" }),
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}
