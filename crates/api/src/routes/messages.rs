//! Direct messages: conversations (one-to-one and groups), messages,
//! reactions, read receipts and message requests.
//!
//! Every change is pushed straight to the members who are online once it's
//! committed. Nothing else has to happen exactly once, so messages don't go
//! through the outbox; a client that misses a push refetches on reconnect.

use std::collections::HashSet;

use althing_domain::{
    ids::{ConversationId, MessageId},
    message::{GroupTitle, MAX_GROUP_MEMBERS, MessageBody, Reaction},
};
use althing_storage::messages::{
    ConversationKind as Kind, ConversationRecord, Delivered, Folder, MemberStatus, MessagingError,
};
use axum::{
    Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post, put},
};

use crate::{
    ApiError, AppState,
    auth::AuthUser,
    dto::{
        AddMembersRequest, ApiJson, ApiQuery, ConversationFolder, ConversationPage,
        ConversationQuery, ConversationStatus, ConversationView, CreateConversationRequest,
        InboxCounts, MarkReadRequest, MemberState, MemberView, MessagePage, MessageView, PageQuery,
        PeopleQuery, PeopleResult, ReactRequest, RenameConversationRequest, SendMessageRequest,
        ServerEvent,
    },
};

/// Messages per page of a conversation's history.
const HISTORY_PAGE: u32 = 40;
const HISTORY_MAX: u32 = 100;
/// People suggested when starting a conversation.
const PEOPLE_LIMIT: u32 = 8;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/conversations", get(list).post(create))
        .route("/conversations/{id}", get(get_one).patch(rename))
        .route("/conversations/{id}/messages", get(history).post(send))
        .route("/conversations/{id}/members", post(add_members))
        .route("/conversations/{id}/leave", post(leave))
        .route("/conversations/{id}/accept", post(accept))
        .route("/conversations/{id}/decline", post(decline))
        .route("/conversations/{id}/read", post(mark_read))
        .route("/messages/unread-count", get(counts))
        .route("/messages/{id}", delete(unsend))
        .route("/messages/{id}/reaction", put(react).delete(unreact))
        .route("/people", get(people))
}

impl From<MessagingError> for ApiError {
    fn from(error: MessagingError) -> Self {
        match error {
            MessagingError::NotFound => Self::NotFound("Conversation"),
            MessagingError::Blocked => Self::Forbidden,
            MessagingError::SelfMessage => Self::BadRequest("You can't message yourself.".into()),
            MessagingError::NotAGroup => Self::BadRequest("Only groups can do that.".into()),
            MessagingError::GroupFull => Self::BadRequest(format!(
                "A group can have at most {MAX_GROUP_MEMBERS} people."
            )),
            MessagingError::Storage(error) => error.into(),
        }
    }
}

fn conversation_id(id: &str) -> Result<(), ApiError> {
    id.parse::<ConversationId>()
        .map(|_| ())
        .map_err(|_| ApiError::NotFound("Conversation"))
}

fn message_id(id: &str) -> Result<(), ApiError> {
    id.parse::<MessageId>()
        .map(|_| ())
        .map_err(|_| ApiError::NotFound("Message"))
}

// ---------------------------------------------------------------- views

/// How `viewer` sees a conversation. Read receipts and presence only come
/// from people who have joined, and only once the viewer has too.
fn view(state: &AppState, viewer: &str, c: ConversationRecord) -> ConversationView {
    let viewer_joined = c.status == MemberStatus::Accepted;
    let members = c
        .members
        .into_iter()
        .map(|m| {
            let joined = m.status == MemberStatus::Accepted;
            let online = c.kind == Kind::Direct
                && viewer_joined
                && joined
                && m.user.id != viewer
                && state.hub().is_online(&m.user.id);
            MemberView {
                state: match m.status {
                    MemberStatus::Accepted => MemberState::Joined,
                    MemberStatus::Request | MemberStatus::Declined => MemberState::Pending,
                    MemberStatus::Left => MemberState::Left,
                },
                last_read_id: if joined { m.last_read_id } else { None },
                online,
                user: m.user.into(),
            }
        })
        .collect();
    ConversationView {
        id: c.id,
        kind: c.kind.into(),
        title: c.title,
        status: match c.status {
            MemberStatus::Request => ConversationStatus::Request,
            MemberStatus::Declined => ConversationStatus::Declined,
            MemberStatus::Accepted | MemberStatus::Left => ConversationStatus::Accepted,
        },
        members,
        last_message: c.last_message.map(Into::into),
        unread_count: c.unread_count,
        can_send: !c.blocked,
        created_at: c.created_at,
    }
}

async fn load(state: &AppState, viewer: &str, id: &str) -> Result<ConversationView, ApiError> {
    let record = state
        .db()
        .messages()
        .get(viewer, id)
        .await?
        .ok_or(ApiError::NotFound("Conversation"))?;
    Ok(view(state, viewer, record))
}

// ---------------------------------------------------------------- pushes

/// Tells everyone in `delivered.audience` about a new message, each with
/// their own badge count.
async fn push_message(state: &AppState, delivered: &Delivered, client_id: Option<String>) {
    let message = MessageView::from(delivered.message.clone());
    for user in &delivered.audience {
        if !state.hub().is_online(user) {
            continue;
        }
        let inbox = match state.db().messages().counts(user).await {
            Ok(counts) => counts.into(),
            Err(error) => {
                tracing::warn!(%error, "couldn't count unread messages");
                continue;
            }
        };
        state.push(
            user,
            &ServerEvent::Message {
                message: message.clone(),
                client_id: client_id.clone(),
                inbox,
            },
        );
    }
}

fn push_all(state: &AppState, audience: &[String], event: &ServerEvent) {
    for user in audience {
        state.push(user, event);
    }
}

/// The user's badge, in all their tabs.
async fn push_inbox(state: &AppState, user: &str) -> Result<InboxCounts, ApiError> {
    let inbox: InboxCounts = state.db().messages().counts(user).await?.into();
    state.push(user, &ServerEvent::Inbox { inbox });
    Ok(inbox)
}

/// A group changed: the system message, then "refetch it".
async fn push_group_change(state: &AppState, delivered: &Delivered) {
    push_message(state, delivered, None).await;
    push_all(
        state,
        &delivered.audience,
        &ServerEvent::ConversationUpdated {
            conversation_id: delivered.message.conversation_id.clone(),
        },
    );
}

// ---------------------------------------------------------------- handlers

/// `GET /conversations?folder=inbox|requests` — most recently active first.
async fn list(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiQuery(query): ApiQuery<ConversationQuery>,
) -> Result<ApiJson<ConversationPage>, ApiError> {
    let folder = match query.folder {
        ConversationFolder::Inbox => Folder::Inbox,
        ConversationFolder::Requests => Folder::Requests,
    };
    let page = query.page();
    let result = state
        .db()
        .messages()
        .list(&user.id, folder, page.cursor.as_deref(), page.limit())
        .await?;
    Ok(ApiJson(ConversationPage {
        items: result
            .items
            .into_iter()
            .map(|c| view(&state, &user.id, c))
            .collect(),
        next_cursor: result.next_cursor,
    }))
}

/// `POST /conversations` — one username opens the one-to-one conversation
/// with them; more start a group.
async fn create(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiJson(request): ApiJson<CreateConversationRequest>,
) -> Result<(StatusCode, ApiJson<ConversationView>), ApiError> {
    let mut seen = HashSet::new();
    let mut others = Vec::new();
    for username in &request.usernames {
        let found = state
            .db()
            .users()
            .find_by_username(username)
            .await?
            .ok_or(ApiError::NotFound("User"))?;
        if found.id != user.id && seen.insert(found.id.clone()) {
            others.push(found.id);
        }
    }
    match others.as_slice() {
        [] => Err(ApiError::field("usernames", "Choose someone to message.")),
        [other] if request.title.trim().is_empty() => {
            let id = state
                .db()
                .messages()
                .open_direct(&user.id, other)
                .await
                .map_err(blocked_message)?;
            Ok((StatusCode::OK, ApiJson(load(&state, &user.id, &id).await?)))
        }
        _ => {
            if others.len() + 1 > MAX_GROUP_MEMBERS {
                return Err(MessagingError::GroupFull.into());
            }
            let title = GroupTitle::parse(&request.title)
                .map_err(|error| ApiError::Validation(vec![error]))?;
            let delivered = state
                .db()
                .messages()
                .create_group(&user.id, title, others)
                .await
                .map_err(blocked_message)?;
            push_message(&state, &delivered, None).await;
            let id = delivered.message.conversation_id;
            Ok((
                StatusCode::CREATED,
                ApiJson(load(&state, &user.id, &id).await?),
            ))
        }
    }
}

/// Blocks say why, since the person chose who to add.
fn blocked_message(error: MessagingError) -> ApiError {
    match error {
        MessagingError::Blocked => ApiError::BadRequest(
            "You can't message someone you've blocked or who has blocked you.".into(),
        ),
        other => other.into(),
    }
}

/// `GET /conversations/{id}`
async fn get_one(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
) -> Result<ApiJson<ConversationView>, ApiError> {
    conversation_id(&id)?;
    Ok(ApiJson(load(&state, &user.id, &id).await?))
}

/// `PATCH /conversations/{id}` — rename a group.
async fn rename(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<RenameConversationRequest>,
) -> Result<ApiJson<ConversationView>, ApiError> {
    conversation_id(&id)?;
    let title =
        GroupTitle::parse(&request.title).map_err(|error| ApiError::Validation(vec![error]))?;
    let delivered = state.db().messages().rename(&user.id, &id, title).await?;
    push_group_change(&state, &delivered).await;
    Ok(ApiJson(load(&state, &user.id, &id).await?))
}

/// `POST /conversations/{id}/members` — add people to a group.
async fn add_members(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<AddMembersRequest>,
) -> Result<ApiJson<ConversationView>, ApiError> {
    conversation_id(&id)?;
    let mut users = Vec::new();
    for username in &request.usernames {
        let found = state
            .db()
            .users()
            .find_by_username(username)
            .await?
            .ok_or(ApiError::NotFound("User"))?;
        users.push(found.id);
    }
    if let Some(delivered) = state
        .db()
        .messages()
        .add_members(&user.id, &id, users)
        .await
        .map_err(blocked_message)?
    {
        push_group_change(&state, &delivered).await;
    }
    Ok(ApiJson(load(&state, &user.id, &id).await?))
}

/// `POST /conversations/{id}/leave` — leave a group.
async fn leave(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    conversation_id(&id)?;
    let delivered = state.db().messages().leave(&user.id, &id).await?;
    push_group_change(&state, &delivered).await;
    push_inbox(&state, &user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /conversations/{id}/accept` — move a request to the inbox.
async fn accept(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
) -> Result<ApiJson<ConversationView>, ApiError> {
    conversation_id(&id)?;
    state.db().messages().accept(&user.id, &id).await?;
    after_status_change(&state, &user.id, &id).await?;
    Ok(ApiJson(load(&state, &user.id, &id).await?))
}

/// `POST /conversations/{id}/decline` — delete a request (the sender
/// isn't told).
async fn decline(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    conversation_id(&id)?;
    state.db().messages().decline(&user.id, &id).await?;
    push_inbox(&state, &user.id).await?;
    state.push(
        &user.id,
        &ServerEvent::ConversationUpdated {
            conversation_id: id,
        },
    );
    Ok(StatusCode::NO_CONTENT)
}

/// Accepting shows the others that the viewer joined (receipts, presence).
async fn after_status_change(state: &AppState, viewer: &str, id: &str) -> Result<(), ApiError> {
    push_inbox(state, viewer).await?;
    let audience = state.db().messages().audience(id).await?;
    push_all(
        state,
        &audience,
        &ServerEvent::ConversationUpdated {
            conversation_id: id.to_owned(),
        },
    );
    Ok(())
}

/// `POST /conversations/{id}/read` — read up to a message. Others see the
/// receipt; the reader's other tabs update their badge.
async fn mark_read(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<MarkReadRequest>,
) -> Result<ApiJson<InboxCounts>, ApiError> {
    conversation_id(&id)?;
    message_id(&request.message_id)?;
    let moved = state
        .db()
        .messages()
        .mark_read(&user.id, &id, &request.message_id)
        .await?;
    if !moved {
        return Ok(ApiJson(
            state.db().messages().counts(&user.id).await?.into(),
        ));
    }
    let audience = state.db().messages().audience(&id).await?;
    let receipt = ServerEvent::Read {
        conversation_id: id,
        user_id: user.id.clone(),
        message_id: request.message_id,
    };
    for member in audience.iter().filter(|m| **m != user.id) {
        state.push(member, &receipt);
    }
    Ok(ApiJson(push_inbox(&state, &user.id).await?))
}

/// `GET /conversations/{id}/messages` — newest first.
async fn history(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<ApiJson<MessagePage>, ApiError> {
    conversation_id(&id)?;
    let limit = query.limit.unwrap_or(HISTORY_PAGE).clamp(1, HISTORY_MAX);
    let messages = state
        .db()
        .messages()
        .history(&user.id, &id, query.cursor.as_deref(), limit)
        .await?
        .ok_or(ApiError::NotFound("Conversation"))?;
    let next_cursor = (messages.len() == limit as usize)
        .then(|| messages.last().map(|m| m.id.clone()))
        .flatten();
    Ok(ApiJson(MessagePage {
        items: messages.into_iter().map(Into::into).collect(),
        next_cursor,
    }))
}

/// `POST /conversations/{id}/messages`
async fn send(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<SendMessageRequest>,
) -> Result<(StatusCode, ApiJson<MessageView>), ApiError> {
    conversation_id(&id)?;
    state.limits().messages_per_user.hit(&user.id)?;
    let body =
        MessageBody::parse(&request.body).map_err(|error| ApiError::Validation(vec![error]))?;
    let client_id = request
        .client_id
        .filter(|c| !c.is_empty())
        .map(|c| {
            if c.len() <= 64 && c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-') {
                Ok(c)
            } else {
                Err(ApiError::field(
                    "client_id",
                    "Use letters, digits and dashes (at most 64).",
                ))
            }
        })
        .transpose()?;
    let delivered = state
        .db()
        .messages()
        .send(&user.id, &id, body, client_id.clone())
        .await
        .map_err(|error| match error {
            MessagingError::Blocked => {
                ApiError::BadRequest("You can't reply to this conversation.".into())
            }
            other => other.into(),
        })?;
    if delivered.duplicate {
        return Ok((StatusCode::OK, ApiJson(delivered.message.into())));
    }
    push_message(&state, &delivered, client_id).await;
    Ok((StatusCode::CREATED, ApiJson(delivered.message.into())))
}

/// `DELETE /messages/{id}` — unsend your own message.
async fn unsend(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
) -> Result<ApiJson<MessageView>, ApiError> {
    message_id(&id)?;
    let delivered = state
        .db()
        .messages()
        .unsend(&user.id, &id)
        .await
        .map_err(message_not_found)?;
    Ok(ApiJson(updated(&state, delivered)))
}

/// `PUT /messages/{id}/reaction` — react (replacing an earlier reaction).
async fn react(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<ReactRequest>,
) -> Result<ApiJson<MessageView>, ApiError> {
    message_id(&id)?;
    let reaction =
        Reaction::parse(&request.emoji).map_err(|error| ApiError::Validation(vec![error]))?;
    let delivered = state
        .db()
        .messages()
        .react(&user.id, &id, Some(reaction))
        .await
        .map_err(message_not_found)?;
    Ok(ApiJson(updated(&state, delivered)))
}

/// `DELETE /messages/{id}/reaction`
async fn unreact(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    Path(id): Path<String>,
) -> Result<ApiJson<MessageView>, ApiError> {
    message_id(&id)?;
    let delivered = state
        .db()
        .messages()
        .react(&user.id, &id, None)
        .await
        .map_err(message_not_found)?;
    Ok(ApiJson(updated(&state, delivered)))
}

fn message_not_found(error: MessagingError) -> ApiError {
    match error {
        MessagingError::NotFound => ApiError::NotFound("Message"),
        other => other.into(),
    }
}

fn updated(state: &AppState, delivered: Delivered) -> MessageView {
    let message = MessageView::from(delivered.message);
    push_all(
        state,
        &delivered.audience,
        &ServerEvent::MessageUpdated {
            message: message.clone(),
        },
    );
    message
}

/// `GET /messages/unread-count` — the Messages badge.
async fn counts(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
) -> Result<ApiJson<InboxCounts>, ApiError> {
    Ok(ApiJson(
        state.db().messages().counts(&user.id).await?.into(),
    ))
}

/// `GET /people?q=` — who to message: people you follow first.
async fn people(
    State(state): State<AppState>,
    AuthUser { user }: AuthUser,
    ApiQuery(query): ApiQuery<PeopleQuery>,
) -> Result<ApiJson<PeopleResult>, ApiError> {
    let q: String = query.q.chars().take(40).collect();
    let found = state
        .db()
        .users()
        .lookup(&user.id, &q, PEOPLE_LIMIT)
        .await?;
    Ok(ApiJson(PeopleResult {
        items: found.into_iter().map(Into::into).collect(),
    }))
}
