//! `GET /api/v1/ws`: the WebSocket that pushes notifications, new posts and
//! messages, and receives typing indicators.
//!
//! Nothing is lost while it's down: everything lives in the database, and a
//! client that reconnects with `?since=<cursor>` is sent the posts it missed
//! in its first message (and refetches what's on screen).
//!
//! Presence ("online") is kept in memory only: a user is online while they
//! have at least one connection. The people they talk to one-to-one are told
//! when that changes; going offline is announced after a short grace period,
//! so reloading a page doesn't flicker.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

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
    dto::{ApiQuery, ClientEvent, NewPostView, PostView, ServerEvent},
};

/// At most this many missed posts are reported on reconnect.
const MAX_MISSED_POSTS: u32 = 20;

/// Keeps idle connections open through proxies, and finds dead ones.
const PING_INTERVAL: Duration = Duration::from_secs(30);

/// A user who disconnects is announced offline only if they haven't come
/// back by then (a reload, a flaky network).
const OFFLINE_GRACE: Duration = Duration::from_secs(5);

/// Typing in the same conversation is passed on at most this often per
/// connection, whatever the client sends.
const TYPING_THROTTLE: Duration = Duration::from_secs(2);

/// Client messages larger than this are ignored.
const MAX_CLIENT_MESSAGE: usize = 1024;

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
    let was_online = state.hub().is_online(&user.id);
    let subscription = state.hub().subscribe(&user.id);
    let hello = hello(&state, &user.id, query.since.as_deref()).await?;
    let hello = serde_json::to_string(&hello).map_err(ApiError::internal)?;
    if !was_online {
        tokio::spawn(announce_presence(state.clone(), user.id.clone(), true));
    }
    Ok(upgrade.on_upgrade(move |socket| async move {
        let user = user.id;
        run(socket, &state, subscription, hello).await;
        // The subscription is gone: if that was the last tab, say so soon.
        tokio::spawn(async move {
            tokio::time::sleep(OFFLINE_GRACE).await;
            if !state.hub().is_online(&user) {
                announce_presence(state, user, false).await;
            }
        });
    }))
}

/// Tells the people `user` talks to one-to-one (those online) that they
/// came online or went offline.
async fn announce_presence(state: AppState, user: String, online: bool) {
    let partners = match state.db().messages().direct_partners(&user).await {
        Ok(partners) => partners,
        Err(error) => {
            tracing::warn!(%error, "couldn't look up who to tell about presence");
            return;
        }
    };
    let event = ServerEvent::Presence {
        user_id: user,
        online,
    };
    for partner in partners {
        state.push(&partner, &event);
    }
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
    let inbox = state.db().messages().counts(user).await?.into();
    Ok(ServerEvent::Hello {
        unread_notifications,
        new_posts,
        cursor,
        inbox,
    })
}

/// Forwards hub messages to the socket, and handles what the client sends,
/// until either side goes away.
async fn run(
    mut socket: WebSocket,
    state: &AppState,
    mut subscription: Subscription<Arc<str>>,
    hello: String,
) {
    if socket.send(Message::Text(hello.into())).await.is_err() {
        return;
    }
    let user = subscription.user().to_owned();
    let mut typing_sent: HashMap<String, Instant> = HashMap::new();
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
                Some(Ok(Message::Text(text))) => {
                    handle_client_event(state, &user, text.as_str(), &mut typing_sent).await;
                    continue;
                }
                // Pongs are handled by the library.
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

/// Passes a typing indicator on to the conversation's other members. Bad
/// or unauthorized messages are ignored: the client can't act on an error.
async fn handle_client_event(
    state: &AppState,
    user: &str,
    text: &str,
    typing_sent: &mut HashMap<String, Instant>,
) {
    if text.len() > MAX_CLIENT_MESSAGE {
        return;
    }
    let Ok(ClientEvent::Typing { conversation_id }) = serde_json::from_str(text) else {
        return;
    };
    let now = Instant::now();
    if typing_sent
        .get(&conversation_id)
        .is_some_and(|sent| now.duration_since(*sent) < TYPING_THROTTLE)
    {
        return;
    }
    typing_sent.retain(|_, sent| now.duration_since(*sent) < TYPING_THROTTLE);
    typing_sent.insert(conversation_id.clone(), now);

    let audience = match state
        .db()
        .messages()
        .typing_audience(user, &conversation_id)
        .await
    {
        Ok(Some(audience)) => audience,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(%error, "couldn't check a typing indicator");
            return;
        }
    };
    let event = ServerEvent::Typing {
        conversation_id,
        user_id: user.to_owned(),
    };
    for member in audience {
        state.push(&member, &event);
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
