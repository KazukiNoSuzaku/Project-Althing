mod common;

use std::time::Duration;

use axum::http::{Method, StatusCode, header};
use common::TestApp;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Message, client::IntoClientRequest},
};

async fn post(app: &TestApp, cookie: &str, body: Value) -> String {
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
    post(app, cookie, json!({ "posts": [{ "body": text }] })).await
}

async fn like(app: &TestApp, cookie: &str, post: &str, on: bool) {
    let method = if on { Method::POST } else { Method::DELETE };
    let response = app
        .json(
            method,
            &format!("/api/v1/posts/{post}/like"),
            Some(cookie),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::OK);
}

async fn notifications(app: &TestApp, cookie: &str, filter: &str) -> Vec<Value> {
    let page = app
        .get(
            &format!("/api/v1/notifications?filter={filter}"),
            Some(cookie),
        )
        .await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.json());
    page.json()["items"].as_array().expect("items").clone()
}

async fn unread(app: &TestApp, cookie: &str) -> i64 {
    app.get("/api/v1/notifications/unread-count", Some(cookie))
        .await
        .json()["count"]
        .as_i64()
        .expect("count")
}

fn usernames(item: &Value) -> Vec<&str> {
    item["actors"]
        .as_array()
        .expect("actors")
        .iter()
        .map(|a| a["username"].as_str().expect("username"))
        .collect()
}

#[tokio::test]
async fn likes_on_a_post_group_until_read() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let post = text(&app, &ada, "group me").await;
    let mut fans = Vec::new();
    for name in ["bob", "cyd", "dan", "eve"] {
        let cookie = app.signup(name).await;
        like(&app, &cookie, &post, true).await;
        fans.push(cookie);
    }
    app.dispatch().await;

    let items = notifications(&app, &ada, "all").await;
    assert_eq!(items.len(), 1, "four likes, one notification");
    assert_eq!(items[0]["kind"], "like");
    assert_eq!(items[0]["actor_count"], 4);
    assert_eq!(usernames(&items[0]), ["eve", "dan", "cyd"], "newest three");
    assert_eq!(items[0]["post"]["id"], post.as_str());
    assert_eq!(items[0]["read"], false);
    assert_eq!(unread(&app, &ada).await, 1);

    // Unliking and liking again doesn't notify twice.
    like(&app, &fans[0], &post, false).await;
    like(&app, &fans[0], &post, true).await;
    app.dispatch().await;
    assert_eq!(notifications(&app, &ada, "all").await[0]["actor_count"], 4);

    // Once read, the next like starts a new group.
    let read = app
        .json(Method::POST, "/api/v1/notifications/read", Some(&ada), None)
        .await;
    assert_eq!(read.json()["count"], 0);
    assert_eq!(unread(&app, &ada).await, 0);
    let fay = app.signup("fay").await;
    like(&app, &fay, &post, true).await;
    app.dispatch().await;
    let items = notifications(&app, &ada, "all").await;
    assert_eq!(items.len(), 2);
    assert_eq!(usernames(&items[0]), ["fay"]);
    assert_eq!(items[0]["read"], false);
    assert_eq!(items[1]["read"], true);
    assert_eq!(unread(&app, &ada).await, 1);
}

#[tokio::test]
async fn events_are_handled_exactly_once() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let post = text(&app, &ada, "once").await;
    like(&app, &bob, &post, true).await;

    let db = app.state.db();
    let pending = db.outbox().pending(10).await.expect("pending");
    let like_event = pending
        .iter()
        .find(|e| e.kind == "like.created")
        .expect("like event");
    let first = db.notifications().handle(like_event).await.expect("handle");
    let again = db.notifications().handle(like_event).await.expect("handle");
    assert_eq!(first.deliveries.len(), 1);
    assert!(
        again.deliveries.is_empty(),
        "a retried event changes nothing"
    );

    app.dispatch().await;
    assert_eq!(app.dispatch().await, 0, "nothing left");
    assert_eq!(notifications(&app, &ada, "all").await[0]["actor_count"], 1);
}

#[tokio::test]
async fn replies_quotes_mentions_and_follows() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cyd = app.signup("cyd").await;
    let original = text(&app, &ada, "hello").await;

    app.json(Method::POST, "/api/v1/users/ada/follow", Some(&bob), None)
        .await;
    // A reply that also mentions Ada notifies her once, as a reply.
    post(
        &app,
        &bob,
        json!({ "reply_to": original, "posts": [{ "body": "hi @ada" }] }),
    )
    .await;
    post(
        &app,
        &cyd,
        json!({ "quote_of": original, "posts": [{ "body": "look" }] }),
    )
    .await;
    text(&app, &cyd, "cc @ada").await;
    // Her own activity doesn't notify her.
    like(&app, &ada, &original, true).await;
    app.dispatch().await;

    let all = notifications(&app, &ada, "all").await;
    let kinds: Vec<&str> = all
        .iter()
        .map(|n| n["kind"].as_str().expect("kind"))
        .collect();
    assert_eq!(kinds, ["mention", "quote", "reply", "follow"]);
    assert_eq!(all[2]["post"]["body"], "hi @ada", "a reply shows the reply");
    assert!(all[3]["post"].is_null());

    assert_eq!(notifications(&app, &ada, "mentions").await.len(), 3);
    let follows = notifications(&app, &ada, "follows").await;
    assert_eq!(follows.len(), 1);
    assert_eq!(usernames(&follows[0]), ["bob"]);
}

#[tokio::test]
async fn blocks_and_deletes_remove_notifications() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cyd = app.signup("cyd").await;
    let original = text(&app, &ada, "hello").await;
    like(&app, &bob, &original, true).await;
    like(&app, &cyd, &original, true).await;
    let reply = post(
        &app,
        &cyd,
        json!({ "reply_to": original, "posts": [{ "body": "first" }] }),
    )
    .await;
    app.dispatch().await;
    assert_eq!(unread(&app, &ada).await, 2);

    // Blocking Bob hides him from the like group.
    app.json(Method::POST, "/api/v1/users/bob/block", Some(&ada), None)
        .await;
    let items = notifications(&app, &ada, "all").await;
    let likes = items.iter().find(|n| n["kind"] == "like").expect("likes");
    assert_eq!(usernames(likes), ["cyd"]);
    assert_eq!(likes["actor_count"], 1);

    // Deleting the reply removes its notification.
    app.json(
        Method::DELETE,
        &format!("/api/v1/posts/{reply}"),
        Some(&cyd),
        None,
    )
    .await;
    app.dispatch().await;
    let items = notifications(&app, &ada, "all").await;
    assert!(items.iter().all(|n| n["kind"] != "reply"));
    assert_eq!(unread(&app, &ada).await, 1);
}

#[tokio::test]
async fn notifications_need_login_and_a_valid_filter() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    assert_eq!(
        app.get("/api/v1/notifications", None).await.status,
        StatusCode::UNAUTHORIZED
    );
    let bad = app
        .get("/api/v1/notifications?filter=everything", Some(&ada))
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}

// ---------------------------------------------------------------- WebSocket

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn open_socket(address: &str, cookie: &str, since: Option<&str>) -> Socket {
    let query = since.map(|s| format!("?since={s}")).unwrap_or_default();
    let mut request = format!("ws://{address}/api/v1/ws{query}")
        .into_client_request()
        .expect("request");
    request
        .headers_mut()
        .insert(header::COOKIE, cookie.parse().expect("cookie"));
    let (socket, _) = connect_async(request).await.expect("connect");
    socket
}

/// The next JSON message, skipping pings.
async fn next(socket: &mut Socket) -> Value {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(5), socket.next())
            .await
            .expect("a message within 5 s")
            .expect("open")
            .expect("valid frame");
        if let Message::Text(text) = message {
            return serde_json::from_str(&text).expect("json");
        }
    }
}

#[tokio::test]
async fn websocket_pushes_notifications_and_new_posts() {
    let app = TestApp::new().await;
    let address = app.serve().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;

    let mut ada_socket = open_socket(&address, &ada, None).await;
    let hello = next(&mut ada_socket).await;
    assert_eq!(hello["type"], "hello");
    assert_eq!(hello["unread_notifications"], 0);

    // Bob follows Ada: she's told at once, with who it was.
    app.json(Method::POST, "/api/v1/users/ada/follow", Some(&bob), None)
        .await;
    app.dispatch().await;
    let event = next(&mut ada_socket).await;
    assert_eq!(event["type"], "notification");
    assert_eq!(event["unread_notifications"], 1);
    assert_eq!(event["preview"]["kind"], "follow");
    assert_eq!(event["preview"]["actor"]["username"], "bob");

    // Ada posts: Bob (online, following) hears about it.
    let mut bob_socket = open_socket(&address, &bob, None).await;
    let hello = next(&mut bob_socket).await;
    let cursor = hello["cursor"].as_str().expect("cursor").to_owned();
    let first = text(&app, &ada, "live").await;
    app.dispatch().await;
    let event = next(&mut bob_socket).await;
    assert_eq!(event["type"], "new_post");
    assert_eq!(event["post"]["id"], first.as_str());
    assert_eq!(event["post"]["author"]["username"], "ada");
    let cursor_after = event["cursor"].as_str().expect("cursor").to_owned();
    assert!(cursor_after > cursor);

    // Bob drops off; Ada posts again; Bob reconnects and catches up.
    bob_socket.close(None).await.expect("close");
    let second = text(&app, &ada, "while you were away").await;
    app.dispatch().await;
    let mut bob_socket = open_socket(&address, &bob, Some(&cursor_after)).await;
    let hello = next(&mut bob_socket).await;
    let missed: Vec<&str> = hello["new_posts"]
        .as_array()
        .expect("new_posts")
        .iter()
        .map(|p| p["id"].as_str().expect("id"))
        .collect();
    assert_eq!(missed, [second.as_str()], "only what he missed");
    assert_eq!(hello["cursor"], second.as_str());

    // Reading notifications in one tab clears the badge in the others.
    app.json(Method::POST, "/api/v1/notifications/read", Some(&ada), None)
        .await;
    let event = next(&mut ada_socket).await;
    assert_eq!(event["type"], "notification");
    assert_eq!(event["unread_notifications"], 0);
    assert!(event["preview"].is_null());

    ada_socket.send(Message::Close(None)).await.ok();
}

#[tokio::test]
async fn websocket_rejects_other_origins_and_strangers() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;

    let request = axum::http::Request::builder()
        .uri("/api/v1/ws")
        .header(header::HOST, "althing.test")
        .header(header::ORIGIN, "https://evil.example")
        .header(header::COOKIE, &ada)
        .body(axum::body::Body::empty())
        .expect("request");
    assert_eq!(app.send(request).await.status, StatusCode::FORBIDDEN);

    assert_eq!(
        app.get("/api/v1/ws", None).await.status,
        StatusCode::UNAUTHORIZED
    );
}
