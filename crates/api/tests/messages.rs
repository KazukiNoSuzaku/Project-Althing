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

/// Opens a conversation (one username) or starts a group (several).
async fn open(app: &TestApp, cookie: &str, usernames: &[&str], title: &str) -> Value {
    let response = app
        .json(
            Method::POST,
            "/api/v1/conversations",
            Some(cookie),
            Some(json!({ "usernames": usernames, "title": title })),
        )
        .await;
    assert!(
        response.status.is_success(),
        "{}: {:?}",
        response.status,
        response.json()
    );
    response.json()
}

async fn send(app: &TestApp, cookie: &str, conversation: &str, body: &str) -> Value {
    let response = app
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{conversation}/messages"),
            Some(cookie),
            Some(json!({ "body": body })),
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

async fn folder(app: &TestApp, cookie: &str, folder: &str) -> Vec<Value> {
    let page = app
        .get(
            &format!("/api/v1/conversations?folder={folder}"),
            Some(cookie),
        )
        .await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.json());
    page.json()["items"].as_array().expect("items").clone()
}

async fn history(app: &TestApp, cookie: &str, conversation: &str) -> Vec<String> {
    let page = app
        .get(
            &format!("/api/v1/conversations/{conversation}/messages"),
            Some(cookie),
        )
        .await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.json());
    page.json()["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|m| m["body"].as_str().expect("body").to_owned())
        .collect()
}

async fn counts(app: &TestApp, cookie: &str) -> (i64, i64) {
    let response = app.get("/api/v1/messages/unread-count", Some(cookie)).await;
    let body = response.json();
    (
        body["unread"].as_i64().expect("unread"),
        body["requests"].as_i64().expect("requests"),
    )
}

fn member<'a>(conversation: &'a Value, username: &str) -> &'a Value {
    conversation["members"]
        .as_array()
        .expect("members")
        .iter()
        .find(|m| m["user"]["username"] == username)
        .expect("member")
}

#[tokio::test]
async fn one_to_one_between_followers() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    follow(&app, &bob, "ada").await;

    let conversation = open(&app, &ada, &["bob"], "").await;
    assert_eq!(conversation["kind"], "direct");
    assert_eq!(conversation["status"], "accepted");
    assert_eq!(member(&conversation, "bob")["state"], "joined");
    let id = conversation["id"].as_str().expect("id").to_owned();

    // Opening it again (from either side) finds the same conversation.
    assert_eq!(open(&app, &ada, &["bob"], "").await["id"], id.as_str());
    assert_eq!(open(&app, &bob, &["ada"], "").await["id"], id.as_str());

    // Not listed until there's a message.
    assert!(folder(&app, &bob, "inbox").await.is_empty());
    send(&app, &ada, &id, "hi bob").await;
    let reply = send(&app, &bob, &id, "  hey ada\n").await;
    assert_eq!(reply["body"], "hey ada", "trimmed");
    send(&app, &ada, &id, "how are you?").await;

    assert_eq!(
        history(&app, &bob, &id).await,
        ["how are you?", "hey ada", "hi bob"],
        "newest first"
    );
    let inbox = folder(&app, &bob, "inbox").await;
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0]["last_message"]["body"], "how are you?");
    assert_eq!(inbox[0]["unread_count"], 1, "his own reply counts as read");
    assert_eq!(counts(&app, &bob).await, (1, 0));
    assert_eq!(counts(&app, &ada).await, (0, 0));

    // Bob reads it: his badge clears and Ada sees the receipt.
    let last = app
        .get(
            &format!("/api/v1/conversations/{id}/messages?limit=1"),
            Some(&bob),
        )
        .await
        .json()["items"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let read = app
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{id}/read"),
            Some(&bob),
            Some(json!({ "message_id": last })),
        )
        .await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.json()["unread"], 0);
    let seen = app
        .get(&format!("/api/v1/conversations/{id}"), Some(&ada))
        .await
        .json();
    assert_eq!(member(&seen, "bob")["last_read_id"], last.as_str());

    // Strangers can't read it, or tell that it exists.
    let eve = app.signup("eve").await;
    for uri in [
        format!("/api/v1/conversations/{id}"),
        format!("/api/v1/conversations/{id}/messages"),
    ] {
        assert_eq!(
            app.get(&uri, Some(&eve)).await.status,
            StatusCode::NOT_FOUND
        );
    }
    let response = app
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{id}/messages"),
            Some(&eve),
            Some(json!({ "body": "let me in" })),
        )
        .await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn strangers_land_in_requests() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cyd = app.signup("cyd").await;

    // Bob doesn't follow Ada: her message is a request.
    let id = open(&app, &ada, &["bob"], "").await["id"]
        .as_str()
        .expect("id")
        .to_owned();
    send(&app, &ada, &id, "hello, stranger").await;
    assert!(folder(&app, &bob, "inbox").await.is_empty());
    let requests = folder(&app, &bob, "requests").await;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["status"], "request");
    assert_eq!(counts(&app, &bob).await, (0, 1));

    // Reading a request sends no receipt.
    let first = requests[0]["last_message"]["id"].as_str().expect("id");
    app.json(
        Method::POST,
        &format!("/api/v1/conversations/{id}/read"),
        Some(&bob),
        Some(json!({ "message_id": first })),
    )
    .await;
    let seen = app
        .get(&format!("/api/v1/conversations/{id}"), Some(&ada))
        .await
        .json();
    assert_eq!(member(&seen, "bob")["state"], "pending");
    assert!(member(&seen, "bob")["last_read_id"].is_null());

    // Accepting moves it to the inbox, read.
    let accepted = app
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{id}/accept"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(accepted.json()["status"], "accepted");
    assert_eq!(folder(&app, &bob, "inbox").await.len(), 1);
    assert_eq!(counts(&app, &bob).await, (0, 0));

    // Cyd's request is deleted: hidden, and she still sees it as pending.
    let cyd_id = open(&app, &cyd, &["bob"], "").await["id"]
        .as_str()
        .expect("id")
        .to_owned();
    send(&app, &cyd, &cyd_id, "buy my course").await;
    let declined = app
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{cyd_id}/decline"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(declined.status, StatusCode::NO_CONTENT);
    send(&app, &cyd, &cyd_id, "hello??").await;
    assert!(
        folder(&app, &bob, "requests").await.is_empty(),
        "stays hidden"
    );
    assert_eq!(counts(&app, &bob).await, (0, 0));
    let theirs = app
        .get(&format!("/api/v1/conversations/{cyd_id}"), Some(&cyd))
        .await
        .json();
    assert_eq!(member(&theirs, "bob")["state"], "pending");

    // Replying to a request accepts it.
    let dan = app.signup("dan").await;
    let dan_id = open(&app, &dan, &["bob"], "").await["id"]
        .as_str()
        .expect("id")
        .to_owned();
    send(&app, &dan, &dan_id, "hi").await;
    send(&app, &bob, &dan_id, "oh hi dan").await;
    let inbox = folder(&app, &bob, "inbox").await;
    assert_eq!(inbox.len(), 2);
    assert_eq!(inbox[0]["id"], dan_id.as_str(), "most recent first");
}

#[tokio::test]
async fn sends_are_idempotent_and_validated() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    app.signup("bob").await;
    let id = open(&app, &ada, &["bob"], "").await["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let uri = format!("/api/v1/conversations/{id}/messages");

    let body = json!({ "body": "only once", "client_id": "c0ffee-1" });
    let first = app
        .json(Method::POST, &uri, Some(&ada), Some(body.clone()))
        .await;
    let retry = app.json(Method::POST, &uri, Some(&ada), Some(body)).await;
    assert_eq!(first.status, StatusCode::CREATED);
    assert_eq!(retry.status, StatusCode::OK);
    assert_eq!(first.json()["id"], retry.json()["id"]);
    assert_eq!(history(&app, &ada, &id).await, ["only once"]);

    for bad in [
        json!({ "body": "   " }),
        json!({ "body": "x".repeat(2001) }),
        json!({ "body": "ok", "client_id": "no spaces allowed" }),
    ] {
        let response = app.json(Method::POST, &uri, Some(&ada), Some(bad)).await;
        assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    let me = app
        .json(
            Method::POST,
            "/api/v1/conversations",
            Some(&ada),
            Some(json!({ "usernames": ["ada"] })),
        )
        .await;
    assert_eq!(me.status, StatusCode::UNPROCESSABLE_ENTITY, "not yourself");
    let nobody = app
        .json(
            Method::POST,
            "/api/v1/conversations",
            Some(&ada),
            Some(json!({ "usernames": ["nobody_here"] })),
        )
        .await;
    assert_eq!(nobody.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn blocks_stop_one_to_one_messages() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    follow(&app, &bob, "ada").await;
    let id = open(&app, &ada, &["bob"], "").await["id"]
        .as_str()
        .expect("id")
        .to_owned();
    send(&app, &ada, &id, "before").await;

    app.json(Method::POST, "/api/v1/users/ada/block", Some(&bob), None)
        .await;
    let response = app
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{id}/messages"),
            Some(&ada),
            Some(json!({ "body": "after" })),
        )
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    let conversation = app
        .get(&format!("/api/v1/conversations/{id}"), Some(&ada))
        .await
        .json();
    assert_eq!(conversation["can_send"], false);
    let reopen = app
        .json(
            Method::POST,
            "/api/v1/conversations",
            Some(&ada),
            Some(json!({ "usernames": ["bob"] })),
        )
        .await;
    assert_eq!(reopen.status, StatusCode::BAD_REQUEST);

    // Blocked people don't show up when picking someone to message.
    let people = app.get("/api/v1/people?q=bo", Some(&ada)).await.json();
    assert!(people["items"].as_array().expect("items").is_empty());
}

#[tokio::test]
async fn groups_rename_add_and_leave() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    let cyd = app.signup("cyd").await;
    let dan = app.signup("dan").await;
    follow(&app, &bob, "ada").await;

    let group = open(&app, &ada, &["bob", "cyd"], " Book   club ").await;
    assert_eq!(group["kind"], "group");
    assert_eq!(group["title"], "Book club");
    assert_eq!(member(&group, "bob")["state"], "joined", "follows Ada");
    assert_eq!(member(&group, "cyd")["state"], "pending", "doesn't");
    let id = group["id"].as_str().expect("id").to_owned();
    assert_eq!(folder(&app, &bob, "inbox").await.len(), 1);
    assert_eq!(folder(&app, &cyd, "requests").await.len(), 1);

    send(&app, &bob, &id, "first!").await;
    let renamed = app
        .json(
            Method::PATCH,
            &format!("/api/v1/conversations/{id}"),
            Some(&bob),
            Some(json!({ "title": "Readers" })),
        )
        .await;
    assert_eq!(renamed.json()["title"], "Readers");
    let added = app
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{id}/members"),
            Some(&ada),
            Some(json!({ "usernames": ["dan", "bob"] })),
        )
        .await;
    assert_eq!(added.status, StatusCode::OK);
    assert_eq!(
        added.json()["members"].as_array().expect("members").len(),
        4
    );
    let left = app
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{id}/leave"),
            Some(&bob),
            None,
        )
        .await;
    assert_eq!(left.status, StatusCode::NO_CONTENT);

    assert_eq!(
        history(&app, &dan, &id).await,
        [
            "left the group",
            "added dan Test",
            "named the group “Readers”",
            "first!",
            "created the group “Book club”"
        ]
    );
    // Bob is gone, but his name stays on what he wrote.
    assert_eq!(
        app.get(&format!("/api/v1/conversations/{id}"), Some(&bob))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let group = app
        .get(&format!("/api/v1/conversations/{id}"), Some(&ada))
        .await
        .json();
    assert_eq!(member(&group, "bob")["state"], "left");

    // One-to-one conversations can't be renamed or left.
    let direct = open(&app, &ada, &["dan"], "").await["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let response = app
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{direct}/leave"),
            Some(&ada),
            None,
        )
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    drop(dan);
}

#[tokio::test]
async fn reactions_and_unsending() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    follow(&app, &bob, "ada").await;
    let id = open(&app, &ada, &["bob"], "").await["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let message = send(&app, &ada, &id, "react to me").await["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let reaction = format!("/api/v1/messages/{message}/reaction");
    let react = async |cookie: &str, emoji: &str| {
        app.json(
            Method::PUT,
            &reaction,
            Some(cookie),
            Some(json!({ "emoji": emoji })),
        )
        .await
    };
    assert_eq!(react(&bob, "😂").await.status, StatusCode::OK);
    let changed = react(&bob, "❤️").await.json();
    assert_eq!(
        changed["reactions"],
        json!([{ "user_id": member(&open(&app, &ada, &["bob"], "").await, "bob")["user"]["id"], "emoji": "❤️" }]),
        "one reaction per person: the new one replaces the old"
    );
    assert_eq!(
        react(&bob, "lol").await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let removed = app.json(Method::DELETE, &reaction, Some(&bob), None).await;
    assert!(
        removed.json()["reactions"]
            .as_array()
            .expect("r")
            .is_empty()
    );
    react(&bob, "🔥").await;

    // Only the sender can unsend; the reactions go with the text.
    let uri = format!("/api/v1/messages/{message}");
    assert_eq!(
        app.json(Method::DELETE, &uri, Some(&bob), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let unsent = app
        .json(Method::DELETE, &uri, Some(&ada), None)
        .await
        .json();
    assert_eq!(unsent["deleted"], true);
    assert_eq!(unsent["body"], "");
    assert!(unsent["reactions"].as_array().expect("r").is_empty());
    assert_eq!(react(&bob, "🔥").await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn people_lookup_puts_follows_first() {
    let app = TestApp::new().await;
    let ada = app.signup("ada").await;
    app.signup("sam_one").await;
    app.signup("sam_two").await;
    app.signup("samantha").await;
    follow(&app, &ada, "sam_two").await;

    let names = |body: Value| -> Vec<String> {
        body["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|u| u["username"].as_str().expect("username").to_owned())
            .collect()
    };
    assert_eq!(
        names(app.get("/api/v1/people?q=SAM", Some(&ada)).await.json()),
        ["sam_two", "sam_one", "samantha"]
    );
    assert_eq!(
        names(app.get("/api/v1/people?q=sam_", Some(&ada)).await.json()),
        ["sam_two", "sam_one"],
        "_ is literal"
    );
    assert_eq!(
        names(app.get("/api/v1/people", Some(&ada)).await.json()),
        ["sam_two"],
        "no query: who you follow"
    );
    assert!(names(app.get("/api/v1/people?q=ada", Some(&ada)).await.json()).is_empty());
}

// ---------------------------------------------------------------- WebSocket

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn connect(address: &str, cookie: &str) -> Socket {
    let mut request = format!("ws://{address}/api/v1/ws")
        .into_client_request()
        .expect("request");
    request
        .headers_mut()
        .insert(header::COOKIE, cookie.parse().expect("cookie"));
    let (socket, _) = connect_async(request).await.expect("connect");
    socket
}

/// The next message of type `kind`, skipping others.
async fn next_of(socket: &mut Socket, kind: &str) -> Value {
    next_within(socket, kind, 5).await
}

async fn next_within(socket: &mut Socket, kind: &str, seconds: u64) -> Value {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(seconds), socket.next())
            .await
            .unwrap_or_else(|_| panic!("a {kind} message within {seconds} s"))
            .expect("open")
            .expect("valid frame");
        if let Message::Text(text) = message {
            let value: Value = serde_json::from_str(&text).expect("json");
            if value["type"] == kind {
                return value;
            }
        }
    }
}

#[tokio::test]
async fn messages_typing_receipts_and_presence_are_pushed() {
    let app = TestApp::new().await;
    let address = app.serve().await;
    let ada = app.signup("ada").await;
    let bob = app.signup("bob").await;
    follow(&app, &bob, "ada").await;
    let id = open(&app, &ada, &["bob"], "").await["id"]
        .as_str()
        .expect("id")
        .to_owned();
    send(&app, &ada, &id, "are you there?").await;

    let mut ada_socket = connect(&address, &ada).await;
    next_of(&mut ada_socket, "hello").await;
    // Bob comes online: Ada (who talks to him) is told.
    let mut bob_socket = connect(&address, &bob).await;
    let hello = next_of(&mut bob_socket, "hello").await;
    assert_eq!(hello["inbox"], json!({ "unread": 1, "requests": 0 }));
    let presence = next_of(&mut ada_socket, "presence").await;
    assert_eq!(presence["online"], true);
    let bob_id = presence["user_id"].as_str().expect("id").to_owned();
    let conversation = app
        .get(&format!("/api/v1/conversations/{id}"), Some(&ada))
        .await
        .json();
    assert_eq!(member(&conversation, "bob")["online"], true);

    // Bob types: Ada sees it (once, however fast he types).
    for _ in 0..3 {
        bob_socket
            .send(Message::Text(
                json!({ "type": "typing", "conversation_id": id })
                    .to_string()
                    .into(),
            ))
            .await
            .expect("send");
    }
    let typing = next_of(&mut ada_socket, "typing").await;
    assert_eq!(typing["conversation_id"], id.as_str());
    assert_eq!(typing["user_id"], bob_id.as_str());

    // Bob replies: both get it, each with their own badge.
    let response = app
        .json(
            Method::POST,
            &format!("/api/v1/conversations/{id}/messages"),
            Some(&bob),
            Some(json!({ "body": "yes!", "client_id": "tab-1" })),
        )
        .await;
    let sent = response.json();
    let event = next_of(&mut ada_socket, "message").await;
    assert_eq!(event["message"]["id"], sent["id"]);
    assert_eq!(event["inbox"]["unread"], 1);
    let own = next_of(&mut bob_socket, "message").await;
    assert_eq!(own["client_id"], "tab-1", "his tab can match its draft");
    assert_eq!(own["inbox"]["unread"], 0, "replying reads it");

    // Ada reads it: Bob gets the receipt.
    app.json(
        Method::POST,
        &format!("/api/v1/conversations/{id}/read"),
        Some(&ada),
        Some(json!({ "message_id": sent["id"] })),
    )
    .await;
    let receipt = next_of(&mut bob_socket, "read").await;
    assert_eq!(receipt["message_id"], sent["id"]);
    let badge = next_of(&mut ada_socket, "inbox").await;
    assert_eq!(badge["inbox"]["unread"], 0);

    // A reaction reaches both.
    app.json(
        Method::PUT,
        &format!(
            "/api/v1/messages/{}/reaction",
            sent["id"].as_str().expect("id")
        ),
        Some(&ada),
        Some(json!({ "emoji": "❤️" })),
    )
    .await;
    let updated = next_of(&mut bob_socket, "message_updated").await;
    assert_eq!(updated["message"]["reactions"][0]["emoji"], "❤️");

    // Bob leaves: after a moment, Ada is told he's offline.
    bob_socket.close(None).await.expect("close");
    let presence = next_within(&mut ada_socket, "presence", 10).await;
    assert_eq!(presence["online"], false);
}
