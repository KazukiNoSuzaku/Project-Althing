//! `GET /api/v1/ws`: the WebSocket that pushes notifications and new posts.
//!
//! The connection is one-way (server to client). Nothing is lost while it's
//! down: notifications live in the database, and a client that reconnects
//! with `?since=<cursor>` is sent the posts it missed in its first message.

use std::{sync::Arc, time::Duration};

use althing_domain::ids::PostId;
use althing_realtime::{RecvError, Subscription};
use axum::{
    Router,
    extract::{
        FromRequestParts, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{header, request::Parts},
    response::Response,
    routing::get,
};
use serde::Deserialize;

use crate::{
    ApiError, AppState,
    auth::AuthUser,
    dto::{ApiQuery, NewPostView, PostView, ServerEvent},
};

/// At most this many missed posts are reported on reconnect.
const MAX_MISSED_POSTS: u32 = 20;

/// Keeps idle connections open through proxies, and finds dead ones.
const PING_INTERVAL: Duration = Duration::from_secs(30);

pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/ws", get(connect))
}

#[derive(Debug, Deserialize)]
struct ConnectQuery {
    /// The `cursor` of the last message the client received.
    since: Option<String>,
}

async fn connect(
    State(state): State<AppState>,
    _same_origin: SameOrigin,
    AuthUser { user }: AuthUser,
    ApiQuery(query): ApiQuery<ConnectQuery>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    // Subscribe before reading the catch-up state, so anything that happens
    // in between is delivered (possibly twice, never zero times).
    let subscription = state.hub().subscribe(&user.id);
    let hello = hello(&state, &user.id, query.since.as_deref()).await?;
    let hello = serde_json::to_string(&hello).map_err(ApiError::internal)?;
    Ok(upgrade.on_upgrade(move |socket| run(socket, subscription, hello)))
}

async fn hello(state: &AppState, user: &str, since: Option<&str>) -> Result<ServerEvent, ApiError> {
    let unread_notifications = state.db().notifications().unread_count(user).await?;
    // Only a well-formed cursor is used (it's compared with post IDs).
    let since = since.filter(|s| s.parse::<PostId>().is_ok());
    let new_posts: Vec<NewPostView> = match since {
        Some(since) => state
            .db()
            .posts()
            .following_since(user, since, MAX_MISSED_POSTS)
            .await?
            .into_iter()
            .filter(|post| post.author_id != user)
            .map(|post| {
                let post = PostView::from(post);
                NewPostView {
                    id: post.id,
                    author: post.author,
                }
            })
            .collect(),
        None => Vec::new(),
    };
    // The newest post we know of, or "now" (a fresh ID sorts after every
    // existing post).
    let cursor = new_posts
        .first()
        .map_or_else(|| PostId::new().to_string(), |post| post.id.clone());
    Ok(ServerEvent::Hello {
        unread_notifications,
        new_posts,
        cursor,
    })
}

/// Forwards hub messages to the socket until either side goes away.
async fn run(mut socket: WebSocket, mut subscription: Subscription<Arc<str>>, hello: String) {
    if socket.send(Message::Text(hello.into())).await.is_err() {
        return;
    }
    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.tick().await; // the first tick is immediate
    loop {
        let outgoing = tokio::select! {
            message = subscription.recv() => match message {
                Ok(json) => Message::Text(json.as_ref().into()),
                Err(RecvError::Lagged(missed)) => {
                    tracing::debug!(missed, user = subscription.user(), "realtime connection lagged");
                    let resync = serde_json::to_string(&ServerEvent::Resync).unwrap_or_default();
                    Message::Text(resync.into())
                }
                Err(RecvError::Closed) => break,
            },
            incoming = socket.recv() => match incoming {
                // Pongs are handled by the library; the client sends nothing else.
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => continue,
            },
            _ = ping.tick() => Message::Ping(Vec::new().into()),
        };
        if socket.send(outgoing).await.is_err() {
            break;
        }
    }
}

/// Rejects WebSocket handshakes started by pages on other origins.
///
/// Browsers attach cookies to WebSocket handshakes, and the CORS rules that
/// protect `fetch` don't apply to them (cross-site WebSocket hijacking). The
/// `Origin` header can't be forged by a page, so it must match `Host`.
/// Clients that aren't browsers send no `Origin` and are allowed.
struct SameOrigin;

impl FromRequestParts<AppState> for SameOrigin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, ApiError> {
        let Some(origin) = parts.headers.get(header::ORIGIN) else {
            return Ok(Self);
        };
        let host = parts
            .headers
            .get(header::HOST)
            .and_then(|host| host.to_str().ok());
        let matches = origin
            .to_str()
            .ok()
            .and_then(|origin| origin.split_once("://"))
            .is_some_and(|(_, origin_host)| Some(origin_host) == host);
        if matches {
            Ok(Self)
        } else {
            Err(ApiError::Forbidden)
        }
    }
}
