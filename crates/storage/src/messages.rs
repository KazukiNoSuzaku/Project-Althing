//! Direct messages: conversations, their members, messages, reactions and
//! read state.
//!
//! Who sees what:
//! - A conversation started by someone you don't follow waits in your
//!   *requests* until you accept it (or reply, which accepts it). Deleting a
//!   request hides it; the sender isn't told.
//! - Read receipts come from each member's `last_read_id`, and only once a
//!   member has accepted the conversation.
//! - Two people who block each other can't message one-to-one. Blocks don't
//!   remove anyone from a group.

use std::collections::{HashMap, HashSet};

use althing_domain::{
    ids::{ConversationId, MessageId},
    message::{GroupTitle, MAX_GROUP_MEMBERS, MessageBody, Reaction, direct_key},
    time::now_ms,
};
use sqlx::SqliteConnection;

use crate::{
    Db, StorageError,
    posts::{CURSOR_START, placeholders},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationKind {
    Direct,
    Group,
}

/// Where a member is in a conversation. See the migration for each meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberStatus {
    Accepted,
    Request,
    Declined,
    Left,
}

impl MemberStatus {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Request => "request",
            Self::Declined => "declined",
            Self::Left => "left",
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "accepted" => Self::Accepted,
            "request" => Self::Request,
            "declined" => Self::Declined,
            _ => Self::Left,
        }
    }

    /// Still in the conversation (whether or not they've accepted it).
    #[must_use]
    pub fn is_member(self) -> bool {
        self != Self::Left
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    Text,
    /// "added Bob", "left the group", … shown after the sender's name.
    System,
}

/// Which list of conversations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Folder {
    #[default]
    Inbox,
    Requests,
}

/// A person in a conversation.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Participant {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MemberRecord {
    pub user: Participant,
    pub status: MemberStatus,
    pub last_read_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct ReactionRecord {
    pub user_id: String,
    pub emoji: String,
}

#[derive(Debug, Clone)]
pub struct MessageRecord {
    pub id: String,
    pub conversation_id: String,
    pub sender_id: String,
    pub kind: MessageKind,
    /// Empty once unsent.
    pub body: String,
    pub created_at: i64,
    pub deleted: bool,
    /// Oldest first.
    pub reactions: Vec<ReactionRecord>,
}

/// A conversation as one member sees it.
#[derive(Debug, Clone)]
pub struct ConversationRecord {
    pub id: String,
    pub kind: ConversationKind,
    pub title: String,
    pub created_at: i64,
    /// The viewer's own status.
    pub status: MemberStatus,
    pub last_read_id: Option<String>,
    /// Messages from others newer than what the viewer has read.
    pub unread_count: i64,
    /// One-to-one only: one of the two blocks the other, so neither can send.
    pub blocked: bool,
    /// Everyone, including the viewer and people who left, in joining order.
    pub members: Vec<MemberRecord>,
    pub last_message: Option<MessageRecord>,
    /// The inbox position (also the page cursor).
    pub sort_key: String,
}

#[derive(Debug)]
pub struct ConversationPage {
    pub items: Vec<ConversationRecord>,
    pub next_cursor: Option<String>,
}

/// The Messages badge and the requests count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct InboxCounts {
    /// Accepted conversations with something unread.
    pub unread: i64,
    /// Message requests waiting.
    pub requests: i64,
}

/// A message that was written or changed, and who should hear about it.
#[derive(Debug)]
pub struct Delivered {
    pub message: MessageRecord,
    /// Members who can see the conversation (accepted or request), the
    /// sender included.
    pub audience: Vec<String>,
    /// The send was a retry of one already stored: nothing changed.
    pub duplicate: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum MessagingError {
    /// No such conversation or message, or the viewer can't see it.
    #[error("not found")]
    NotFound,
    #[error("one of you blocks the other")]
    Blocked,
    #[error("you can't message yourself")]
    SelfMessage,
    #[error("only groups can do that")]
    NotAGroup,
    #[error("a group can have at most {MAX_GROUP_MEMBERS} people")]
    GroupFull,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl From<sqlx::Error> for MessagingError {
    fn from(error: sqlx::Error) -> Self {
        Self::Storage(error.into())
    }
}

/// Repository for direct messages. Obtain with [`Db::messages`].
pub struct Messages<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn messages(&self) -> Messages<'_> {
        Messages { db: self }
    }
}

// ---------------------------------------------------------------- rows

#[derive(sqlx::FromRow)]
struct ConversationRow {
    id: String,
    kind: String,
    title: String,
    created_at: i64,
    last_message_id: Option<String>,
    status: String,
    last_read_id: Option<String>,
    sort_key: String,
    unread_count: i64,
    blocked: bool,
}

#[derive(sqlx::FromRow)]
struct MemberRow {
    conversation_id: String,
    status: String,
    last_read_id: Option<String>,
    #[sqlx(flatten)]
    user: Participant,
}

#[derive(sqlx::FromRow)]
struct MessageRow {
    id: String,
    conversation_id: String,
    sender_id: String,
    kind: String,
    body: String,
    created_at: i64,
    deleted: bool,
}

impl From<MessageRow> for MessageRecord {
    fn from(row: MessageRow) -> Self {
        Self {
            id: row.id,
            conversation_id: row.conversation_id,
            sender_id: row.sender_id,
            kind: if row.kind == "system" {
                MessageKind::System
            } else {
                MessageKind::Text
            },
            body: row.body,
            created_at: row.created_at,
            deleted: row.deleted,
            reactions: Vec::new(),
        }
    }
}

#[derive(sqlx::FromRow)]
struct ReactionRow {
    message_id: String,
    #[sqlx(flatten)]
    reaction: ReactionRecord,
}

const MESSAGE_COLUMNS: &str =
    "id, conversation_id, sender_id, kind, body, created_at, deleted_at IS NOT NULL AS deleted";

/// One-to-one conversation `c.id` where the viewer (`?1`) and the other
/// person block each other, either way.
const BLOCKED: &str = "(c.kind = 'direct' AND EXISTS ( \
        SELECT 1 FROM conversation_members o JOIN blocks b \
          ON (b.blocker_id = ?1 AND b.blocked_id = o.user_id) \
          OR (b.blocker_id = o.user_id AND b.blocked_id = ?1) \
        WHERE o.conversation_id = c.id AND o.user_id <> ?1))";

/// Conversations of the viewer (`?1`) as `me` joined with `c`.
fn conversation_select(filter: &str) -> String {
    format!(
        "SELECT c.id, c.kind, c.title, c.created_at, c.last_message_id, \
                me.status, me.last_read_id, me.sort_key, \
                (SELECT COUNT(*) FROM messages m WHERE m.conversation_id = c.id \
                    AND m.id > COALESCE(me.last_read_id, '') AND m.sender_id <> ?1) AS unread_count, \
                {BLOCKED} AS blocked \
         FROM conversation_members me JOIN conversations c ON c.id = me.conversation_id \
         WHERE me.user_id = ?1 AND {filter}"
    )
}

// ---------------------------------------------------------------- reads

impl Messages<'_> {
    /// A page of the viewer's conversations, most recently active first.
    /// Conversations without messages yet aren't listed.
    pub async fn list(
        &self,
        viewer: &str,
        folder: Folder,
        before: Option<&str>,
        limit: u32,
    ) -> Result<ConversationPage, StorageError> {
        let filter = match folder {
            Folder::Inbox => "me.status = 'accepted'".to_owned(),
            Folder::Requests => format!("me.status = 'request' AND NOT {BLOCKED}"),
        };
        let sql = conversation_select(&format!(
            "{filter} AND me.sort_key < ?2 AND c.last_message_id IS NOT NULL \
             ORDER BY me.sort_key DESC LIMIT ?3"
        ));
        let rows: Vec<ConversationRow> = sqlx::query_as(&sql)
            .bind(viewer)
            .bind(before.unwrap_or(CURSOR_START))
            .bind(limit)
            .fetch_all(self.db.read())
            .await?;
        let next_cursor = (rows.len() == limit as usize)
            .then(|| rows.last().map(|row| row.sort_key.clone()))
            .flatten();
        let mut conn = self.db.read().acquire().await?;
        let items = complete(&mut conn, rows).await?;
        Ok(ConversationPage { items, next_cursor })
    }

    /// One conversation, if the viewer is in it.
    pub async fn get(
        &self,
        viewer: &str,
        id: &str,
    ) -> Result<Option<ConversationRecord>, StorageError> {
        let sql = conversation_select("c.id = ?2 AND me.status <> 'left'");
        let row: Option<ConversationRow> = sqlx::query_as(&sql)
            .bind(viewer)
            .bind(id)
            .fetch_optional(self.db.read())
            .await?;
        let mut conn = self.db.read().acquire().await?;
        Ok(complete(&mut conn, row.into_iter().collect()).await?.pop())
    }

    /// A page of messages, newest first. `None` if the viewer isn't in the
    /// conversation.
    pub async fn history(
        &self,
        viewer: &str,
        conversation: &str,
        before: Option<&str>,
        limit: u32,
    ) -> Result<Option<Vec<MessageRecord>>, StorageError> {
        let mut conn = self.db.read().acquire().await?;
        if !membership(&mut conn, viewer, conversation)
            .await?
            .is_some_and(|(_, status)| status.is_member())
        {
            return Ok(None);
        }
        let sql = format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages \
             WHERE conversation_id = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3"
        );
        let rows: Vec<MessageRow> = sqlx::query_as(&sql)
            .bind(conversation)
            .bind(before.unwrap_or(CURSOR_START))
            .bind(limit)
            .fetch_all(&mut *conn)
            .await?;
        let mut messages: Vec<MessageRecord> = rows.into_iter().map(Into::into).collect();
        attach_reactions(&mut conn, &mut messages).await?;
        Ok(Some(messages))
    }

    /// The Messages badge.
    pub async fn counts(&self, viewer: &str) -> Result<InboxCounts, StorageError> {
        let sql = format!(
            "SELECT \
                COALESCE(SUM(me.status = 'accepted' AND c.last_message_id > COALESCE(me.last_read_id, '')), 0) AS unread, \
                COALESCE(SUM(me.status = 'request' AND NOT {BLOCKED}), 0) AS requests \
             FROM conversation_members me JOIN conversations c ON c.id = me.conversation_id \
             WHERE me.user_id = ?1 AND me.status IN ('accepted', 'request') AND c.last_message_id IS NOT NULL"
        );
        Ok(sqlx::query_as(&sql)
            .bind(viewer)
            .fetch_one(self.db.read())
            .await?)
    }

    /// The other members who should see `viewer` typing in `conversation`,
    /// or `None` if `viewer` hasn't accepted it.
    pub async fn typing_audience(
        &self,
        viewer: &str,
        conversation: &str,
    ) -> Result<Option<Vec<String>>, StorageError> {
        let mut conn = self.db.read().acquire().await?;
        let accepted = matches!(
            membership(&mut conn, viewer, conversation).await?,
            Some((_, MemberStatus::Accepted))
        );
        if !accepted {
            return Ok(None);
        }
        Ok(Some(
            sqlx::query_scalar(
                "SELECT user_id FROM conversation_members \
                 WHERE conversation_id = ? AND user_id <> ? AND status = 'accepted'",
            )
            .bind(conversation)
            .bind(viewer)
            .fetch_all(&mut *conn)
            .await?,
        ))
    }

    /// Everyone who can see the conversation (for pushing changes to it).
    pub async fn audience(&self, conversation: &str) -> Result<Vec<String>, StorageError> {
        let mut conn = self.db.read().acquire().await?;
        audience(&mut conn, conversation).await
    }

    /// People `user` talks to one-to-one, where both have accepted: the
    /// ones who see when `user` is online.
    pub async fn direct_partners(&self, user: &str) -> Result<Vec<String>, StorageError> {
        Ok(sqlx::query_scalar(
            "SELECT o.user_id FROM conversation_members me \
             JOIN conversations c ON c.id = me.conversation_id AND c.kind = 'direct' \
             JOIN conversation_members o ON o.conversation_id = me.conversation_id AND o.user_id <> me.user_id \
             WHERE me.user_id = ? AND me.status = 'accepted' AND o.status = 'accepted'",
        )
        .bind(user)
        .fetch_all(self.db.read())
        .await?)
    }
}

// ---------------------------------------------------------------- writes

impl Messages<'_> {
    /// The one-to-one conversation between `viewer` and `other`, created
    /// (without messages) if they've never talked. If `other` doesn't follow
    /// `viewer`, it reaches them as a request. Opening a conversation that was
    /// a request to `viewer` accepts it.
    pub async fn open_direct(&self, viewer: &str, other: &str) -> Result<String, MessagingError> {
        if viewer == other {
            return Err(MessagingError::SelfMessage);
        }
        let (viewer, other) = (viewer.to_owned(), other.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    if blocked_between(conn, &viewer, &other).await? {
                        return Err(MessagingError::Blocked);
                    }
                    let key = direct_key(&viewer, &other);
                    let existing: Option<String> =
                        sqlx::query_scalar("SELECT id FROM conversations WHERE direct_key = ?")
                            .bind(&key)
                            .fetch_optional(&mut *conn)
                            .await?;
                    if let Some(id) = existing {
                        sqlx::query(
                            "UPDATE conversation_members SET status = 'accepted' \
                             WHERE conversation_id = ? AND user_id = ? AND status IN ('request', 'declined')",
                        )
                        .bind(&id)
                        .bind(&viewer)
                        .execute(&mut *conn)
                        .await?;
                        return Ok(id);
                    }
                    let id = ConversationId::new().to_string();
                    let now = now_ms();
                    sqlx::query(
                        "INSERT INTO conversations (id, kind, direct_key, created_by, created_at) \
                         VALUES (?, 'direct', ?, ?, ?)",
                    )
                    .bind(&id)
                    .bind(&key)
                    .bind(&viewer)
                    .bind(now)
                    .execute(&mut *conn)
                    .await?;
                    add_member(conn, &id, &viewer, MemberStatus::Accepted, now).await?;
                    let status = initial_status(conn, &other, &viewer).await?;
                    add_member(conn, &id, &other, status, now).await?;
                    Ok(id)
                })
            })
            .await
    }

    /// Starts a group with `creator` and `others` (who must not include
    /// the creator). Each person who doesn't follow the creator gets it as a
    /// request. Returns its first message ("created the group").
    pub async fn create_group(
        &self,
        creator: &str,
        title: GroupTitle,
        others: Vec<String>,
    ) -> Result<Delivered, MessagingError> {
        if others.len() + 1 > MAX_GROUP_MEMBERS {
            return Err(MessagingError::GroupFull);
        }
        let creator = creator.to_owned();
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    for other in &others {
                        if blocked_between(conn, &creator, other).await? {
                            return Err(MessagingError::Blocked);
                        }
                    }
                    let id = ConversationId::new().to_string();
                    let now = now_ms();
                    sqlx::query(
                        "INSERT INTO conversations (id, kind, title, created_by, created_at) \
                         VALUES (?, 'group', ?, ?, ?)",
                    )
                    .bind(&id)
                    .bind(title.as_str())
                    .bind(&creator)
                    .bind(now)
                    .execute(&mut *conn)
                    .await?;
                    add_member(conn, &id, &creator, MemberStatus::Accepted, now).await?;
                    for other in &others {
                        let status = initial_status(conn, other, &creator).await?;
                        add_member(conn, &id, other, status, now).await?;
                    }
                    let body = if title.as_str().is_empty() {
                        "created the group".to_owned()
                    } else {
                        format!("created the group “{}”", title.as_str())
                    };
                    let message =
                        insert_message(conn, &id, &creator, MessageKind::System, &body, None)
                            .await?;
                    Ok(Delivered {
                        audience: audience(conn, &id).await?,
                        message,
                        duplicate: false,
                    })
                })
            })
            .await
    }

    /// Sends a message. Replying to a request accepts it. With a
    /// `client_id`, sending the same message again (after a dropped
    /// connection, say) returns the stored one.
    pub async fn send(
        &self,
        viewer: &str,
        conversation: &str,
        body: MessageBody,
        client_id: Option<String>,
    ) -> Result<Delivered, MessagingError> {
        let (viewer, conversation) = (viewer.to_owned(), conversation.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    let kind = active_membership(conn, &viewer, &conversation).await?;
                    if kind == ConversationKind::Direct
                        && direct_blocked(conn, &viewer, &conversation).await?
                    {
                        return Err(MessagingError::Blocked);
                    }
                    if let Some(client_id) = &client_id {
                        let existing: Option<String> = sqlx::query_scalar(
                            "SELECT id FROM messages WHERE sender_id = ? AND client_id = ? AND conversation_id = ?",
                        )
                        .bind(&viewer)
                        .bind(client_id)
                        .bind(&conversation)
                        .fetch_optional(&mut *conn)
                        .await?;
                        if let Some(id) = existing {
                            return Ok(Delivered {
                                message: load_message(conn, &id).await?,
                                audience: audience(conn, &conversation).await?,
                                duplicate: true,
                            });
                        }
                    }
                    let message = insert_message(
                        conn,
                        &conversation,
                        &viewer,
                        MessageKind::Text,
                        body.as_str(),
                        client_id.as_deref(),
                    )
                    .await?;
                    sqlx::query(
                        "UPDATE conversation_members SET status = 'accepted' \
                         WHERE conversation_id = ? AND user_id = ?",
                    )
                    .bind(&conversation)
                    .bind(&viewer)
                    .execute(&mut *conn)
                    .await?;
                    Ok(Delivered {
                        audience: audience(conn, &conversation).await?,
                        message,
                        duplicate: false,
                    })
                })
            })
            .await
    }

    /// Unsends the viewer's own message: its text and reactions go, a
    /// placeholder stays.
    pub async fn unsend(&self, viewer: &str, message: &str) -> Result<Delivered, MessagingError> {
        let (viewer, message) = (viewer.to_owned(), message.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    let found = find_message(conn, &message)
                        .await?
                        .ok_or(MessagingError::NotFound)?;
                    if found.sender_id != viewer || found.kind == MessageKind::System {
                        return Err(MessagingError::NotFound);
                    }
                    active_membership(conn, &viewer, &found.conversation_id).await?;
                    sqlx::query(
                        "UPDATE messages SET body = '', deleted_at = ? WHERE id = ? AND deleted_at IS NULL",
                    )
                    .bind(now_ms())
                    .bind(&message)
                    .execute(&mut *conn)
                    .await?;
                    sqlx::query("DELETE FROM message_reactions WHERE message_id = ?")
                        .bind(&message)
                        .execute(&mut *conn)
                        .await?;
                    Ok(Delivered {
                        message: load_message(conn, &message).await?,
                        audience: audience(conn, &found.conversation_id).await?,
                        duplicate: false,
                    })
                })
            })
            .await
    }

    /// Sets (or with `None`, removes) the viewer's reaction to a message.
    pub async fn react(
        &self,
        viewer: &str,
        message: &str,
        reaction: Option<Reaction>,
    ) -> Result<Delivered, MessagingError> {
        let (viewer, message) = (viewer.to_owned(), message.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    let found = find_message(conn, &message)
                        .await?
                        .ok_or(MessagingError::NotFound)?;
                    active_membership(conn, &viewer, &found.conversation_id).await?;
                    if found.deleted || found.kind == MessageKind::System {
                        return Err(MessagingError::NotFound);
                    }
                    match reaction {
                        Some(reaction) => {
                            sqlx::query(
                                "INSERT INTO message_reactions (message_id, user_id, emoji, created_at) \
                                 VALUES (?, ?, ?, ?) \
                                 ON CONFLICT (message_id, user_id) DO UPDATE \
                                 SET emoji = excluded.emoji, created_at = excluded.created_at",
                            )
                            .bind(&message)
                            .bind(&viewer)
                            .bind(reaction.as_str())
                            .bind(now_ms())
                            .execute(&mut *conn)
                            .await?;
                        }
                        None => {
                            sqlx::query(
                                "DELETE FROM message_reactions WHERE message_id = ? AND user_id = ?",
                            )
                            .bind(&message)
                            .bind(&viewer)
                            .execute(&mut *conn)
                            .await?;
                        }
                    }
                    Ok(Delivered {
                        message: load_message(conn, &message).await?,
                        audience: audience(conn, &found.conversation_id).await?,
                        duplicate: false,
                    })
                })
            })
            .await
    }

    /// Marks the conversation read up to `message` (never backwards).
    /// Returns `true` if that moved the viewer's read position. Does nothing
    /// for a request, so reading one doesn't tell the sender.
    pub async fn mark_read(
        &self,
        viewer: &str,
        conversation: &str,
        message: &str,
    ) -> Result<bool, MessagingError> {
        let (viewer, conversation, message) = (
            viewer.to_owned(),
            conversation.to_owned(),
            message.to_owned(),
        );
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    active_membership(conn, &viewer, &conversation).await?;
                    let moved = sqlx::query(
                        "UPDATE conversation_members SET last_read_id = ?3 \
                         WHERE conversation_id = ?1 AND user_id = ?2 AND status = 'accepted' \
                           AND (last_read_id IS NULL OR last_read_id < ?3) \
                           AND EXISTS (SELECT 1 FROM messages WHERE id = ?3 AND conversation_id = ?1)",
                    )
                    .bind(&conversation)
                    .bind(&viewer)
                    .bind(&message)
                    .execute(&mut *conn)
                    .await?
                    .rows_affected();
                    Ok(moved == 1)
                })
            })
            .await
    }

    /// Accepts a request (or a request deleted earlier): it moves to the
    /// inbox, read up to now.
    pub async fn accept(&self, viewer: &str, conversation: &str) -> Result<(), MessagingError> {
        self.set_status(viewer, conversation, &["request", "declined"], "accepted")
            .await
    }

    /// Deletes a request: it's hidden, and the sender isn't told.
    pub async fn decline(&self, viewer: &str, conversation: &str) -> Result<(), MessagingError> {
        self.set_status(viewer, conversation, &["request"], "declined")
            .await
    }

    async fn set_status(
        &self,
        viewer: &str,
        conversation: &str,
        from: &'static [&'static str],
        to: &'static str,
    ) -> Result<(), MessagingError> {
        let (viewer, conversation) = (viewer.to_owned(), conversation.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    active_membership(conn, &viewer, &conversation).await?;
                    let sql = format!(
                        "UPDATE conversation_members \
                         SET status = ?3, last_read_id = (SELECT last_message_id FROM conversations WHERE id = ?1) \
                         WHERE conversation_id = ?1 AND user_id = ?2 AND status IN ({})",
                        placeholders(4, from.len())
                    );
                    let mut query = sqlx::query(&sql).bind(&conversation).bind(&viewer).bind(to);
                    for status in from {
                        query = query.bind(*status);
                    }
                    query.execute(&mut *conn).await?;
                    Ok(())
                })
            })
            .await
    }

    /// Renames a group.
    pub async fn rename(
        &self,
        viewer: &str,
        conversation: &str,
        title: GroupTitle,
    ) -> Result<Delivered, MessagingError> {
        let (viewer, conversation) = (viewer.to_owned(), conversation.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    group_membership(conn, &viewer, &conversation).await?;
                    sqlx::query("UPDATE conversations SET title = ? WHERE id = ?")
                        .bind(title.as_str())
                        .bind(&conversation)
                        .execute(&mut *conn)
                        .await?;
                    let body = if title.as_str().is_empty() {
                        "removed the group name".to_owned()
                    } else {
                        format!("named the group “{}”", title.as_str())
                    };
                    let message = insert_message(
                        conn,
                        &conversation,
                        &viewer,
                        MessageKind::System,
                        &body,
                        None,
                    )
                    .await?;
                    Ok(Delivered {
                        message,
                        audience: audience(conn, &conversation).await?,
                        duplicate: false,
                    })
                })
            })
            .await
    }

    /// Adds people to a group. Returns `None` if they were all in it already.
    pub async fn add_members(
        &self,
        viewer: &str,
        conversation: &str,
        users: Vec<String>,
    ) -> Result<Option<Delivered>, MessagingError> {
        let (viewer, conversation) = (viewer.to_owned(), conversation.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    group_membership(conn, &viewer, &conversation).await?;
                    let current: HashSet<String> = sqlx::query_scalar(
                        "SELECT user_id FROM conversation_members \
                         WHERE conversation_id = ? AND status <> 'left'",
                    )
                    .bind(&conversation)
                    .fetch_all(&mut *conn)
                    .await?
                    .into_iter()
                    .collect();
                    let mut seen = HashSet::new();
                    let new: Vec<String> = users
                        .into_iter()
                        .filter(|user| !current.contains(user) && seen.insert(user.clone()))
                        .collect();
                    if new.is_empty() {
                        return Ok(None);
                    }
                    if current.len() + new.len() > MAX_GROUP_MEMBERS {
                        return Err(MessagingError::GroupFull);
                    }
                    let now = now_ms();
                    let mut names = Vec::new();
                    for user in &new {
                        if blocked_between(conn, &viewer, user).await? {
                            return Err(MessagingError::Blocked);
                        }
                        let status = initial_status(conn, user, &viewer).await?;
                        sqlx::query(
                            "INSERT INTO conversation_members (conversation_id, user_id, status, sort_key, joined_at) \
                             VALUES (?1, ?2, ?3, ?4, ?5) \
                             ON CONFLICT (conversation_id, user_id) DO UPDATE \
                             SET status = excluded.status, last_read_id = NULL, joined_at = excluded.joined_at",
                        )
                        .bind(&conversation)
                        .bind(user)
                        .bind(status.as_str())
                        .bind(MessageId::new().to_string())
                        .bind(now)
                        .execute(&mut *conn)
                        .await?;
                        let name: String =
                            sqlx::query_scalar("SELECT display_name FROM users WHERE id = ?")
                                .bind(user)
                                .fetch_one(&mut *conn)
                                .await?;
                        names.push(name);
                    }
                    let body = format!("added {}", join_names(&names));
                    let message = insert_message(
                        conn,
                        &conversation,
                        &viewer,
                        MessageKind::System,
                        &body,
                        None,
                    )
                    .await?;
                    Ok(Some(Delivered {
                        message,
                        audience: audience(conn, &conversation).await?,
                        duplicate: false,
                    }))
                })
            })
            .await
    }

    /// Leaves a group. The others see "left the group"; the leaver's name
    /// stays on their old messages.
    pub async fn leave(
        &self,
        viewer: &str,
        conversation: &str,
    ) -> Result<Delivered, MessagingError> {
        let (viewer, conversation) = (viewer.to_owned(), conversation.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    let kind = active_membership(conn, &viewer, &conversation).await?;
                    if kind != ConversationKind::Group {
                        return Err(MessagingError::NotAGroup);
                    }
                    let message = insert_message(
                        conn,
                        &conversation,
                        &viewer,
                        MessageKind::System,
                        "left the group",
                        None,
                    )
                    .await?;
                    // Told before they go, so their other tabs drop it too.
                    let audience = audience(conn, &conversation).await?;
                    sqlx::query(
                        "UPDATE conversation_members SET status = 'left' \
                         WHERE conversation_id = ? AND user_id = ?",
                    )
                    .bind(&conversation)
                    .bind(&viewer)
                    .execute(&mut *conn)
                    .await?;
                    Ok(Delivered {
                        message,
                        audience,
                        duplicate: false,
                    })
                })
            })
            .await
    }
}

// ---------------------------------------------------------------- helpers

/// "Ada", "Ada and Bob", "Ada, Bob and Cyd".
fn join_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The conversation's kind and the user's status in it.
async fn membership(
    conn: &mut SqliteConnection,
    user: &str,
    conversation: &str,
) -> Result<Option<(ConversationKind, MemberStatus)>, StorageError> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT c.kind, m.status FROM conversations c \
         JOIN conversation_members m ON m.conversation_id = c.id AND m.user_id = ?1 \
         WHERE c.id = ?2",
    )
    .bind(user)
    .bind(conversation)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|(kind, status)| {
        let kind = if kind == "group" {
            ConversationKind::Group
        } else {
            ConversationKind::Direct
        };
        (kind, MemberStatus::parse(&status))
    }))
}

/// The conversation's kind, if `user` is (still) in it.
async fn active_membership(
    conn: &mut SqliteConnection,
    user: &str,
    conversation: &str,
) -> Result<ConversationKind, MessagingError> {
    match membership(conn, user, conversation).await? {
        Some((kind, status)) if status.is_member() => Ok(kind),
        _ => Err(MessagingError::NotFound),
    }
}

/// Changing a group (name, members) takes an accepted member.
async fn group_membership(
    conn: &mut SqliteConnection,
    user: &str,
    conversation: &str,
) -> Result<(), MessagingError> {
    match membership(conn, user, conversation).await? {
        Some((ConversationKind::Group, MemberStatus::Accepted)) => Ok(()),
        Some((ConversationKind::Direct, status)) if status.is_member() => {
            Err(MessagingError::NotAGroup)
        }
        _ => Err(MessagingError::NotFound),
    }
}

async fn blocked_between(
    conn: &mut SqliteConnection,
    a: &str,
    b: &str,
) -> Result<bool, StorageError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM blocks \
         WHERE (blocker_id = ?1 AND blocked_id = ?2) OR (blocker_id = ?2 AND blocked_id = ?1))",
    )
    .bind(a)
    .bind(b)
    .fetch_one(&mut *conn)
    .await?)
}

/// Whether the two people in a one-to-one conversation block each other.
async fn direct_blocked(
    conn: &mut SqliteConnection,
    viewer: &str,
    conversation: &str,
) -> Result<bool, StorageError> {
    let other: Option<String> = sqlx::query_scalar(
        "SELECT user_id FROM conversation_members WHERE conversation_id = ? AND user_id <> ?",
    )
    .bind(conversation)
    .bind(viewer)
    .fetch_optional(&mut *conn)
    .await?;
    match other {
        Some(other) => blocked_between(conn, viewer, &other).await,
        None => Ok(false),
    }
}

/// Someone added by `by` sees the conversation in their inbox if they
/// follow `by`, and as a request otherwise.
async fn initial_status(
    conn: &mut SqliteConnection,
    user: &str,
    by: &str,
) -> Result<MemberStatus, StorageError> {
    let follows: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM follows WHERE follower_id = ? AND followee_id = ?)",
    )
    .bind(user)
    .bind(by)
    .fetch_one(&mut *conn)
    .await?;
    Ok(if follows {
        MemberStatus::Accepted
    } else {
        MemberStatus::Request
    })
}

async fn add_member(
    conn: &mut SqliteConnection,
    conversation: &str,
    user: &str,
    status: MemberStatus,
    now: i64,
) -> Result<(), StorageError> {
    sqlx::query(
        "INSERT INTO conversation_members (conversation_id, user_id, status, sort_key, joined_at) \
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(conversation)
    .bind(user)
    .bind(status.as_str())
    .bind(MessageId::new().to_string())
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Writes a message and moves the conversation to the top of every
/// member's list. The sender has read everything up to their own message.
async fn insert_message(
    conn: &mut SqliteConnection,
    conversation: &str,
    sender: &str,
    kind: MessageKind,
    body: &str,
    client_id: Option<&str>,
) -> Result<MessageRecord, StorageError> {
    let id = MessageId::new().to_string();
    let now = now_ms();
    sqlx::query(
        "INSERT INTO messages (id, conversation_id, sender_id, kind, body, client_id, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(conversation)
    .bind(sender)
    .bind(match kind {
        MessageKind::Text => "text",
        MessageKind::System => "system",
    })
    .bind(body)
    .bind(client_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    sqlx::query("UPDATE conversations SET last_message_id = ?1 WHERE id = ?2")
        .bind(&id)
        .bind(conversation)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE conversation_members \
         SET sort_key = ?1, last_read_id = CASE WHEN user_id = ?3 THEN ?1 ELSE last_read_id END \
         WHERE conversation_id = ?2",
    )
    .bind(&id)
    .bind(conversation)
    .bind(sender)
    .execute(&mut *conn)
    .await?;
    Ok(MessageRecord {
        id,
        conversation_id: conversation.to_owned(),
        sender_id: sender.to_owned(),
        kind,
        body: body.to_owned(),
        created_at: now,
        deleted: false,
        reactions: Vec::new(),
    })
}

async fn find_message(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<Option<MessageRecord>, StorageError> {
    let sql = format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id = ?");
    let row: Option<MessageRow> = sqlx::query_as(&sql)
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
    let mut messages: Vec<MessageRecord> = row.into_iter().map(Into::into).collect();
    attach_reactions(conn, &mut messages).await?;
    Ok(messages.pop())
}

/// A message that must exist (it was just found or written in this transaction).
async fn load_message(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<MessageRecord, StorageError> {
    find_message(conn, id)
        .await?
        .ok_or(StorageError::Database(sqlx::Error::RowNotFound))
}

/// Members who can see the conversation: accepted or request.
async fn audience(
    conn: &mut SqliteConnection,
    conversation: &str,
) -> Result<Vec<String>, StorageError> {
    Ok(sqlx::query_scalar(
        "SELECT user_id FROM conversation_members \
         WHERE conversation_id = ? AND status IN ('accepted', 'request')",
    )
    .bind(conversation)
    .fetch_all(&mut *conn)
    .await?)
}

async fn attach_reactions(
    conn: &mut SqliteConnection,
    messages: &mut [MessageRecord],
) -> Result<(), StorageError> {
    if messages.is_empty() {
        return Ok(());
    }
    let sql = format!(
        "SELECT message_id, user_id, emoji FROM message_reactions \
         WHERE message_id IN ({}) ORDER BY created_at, user_id",
        placeholders(1, messages.len())
    );
    let mut query = sqlx::query_as::<_, ReactionRow>(&sql);
    for message in messages.iter() {
        query = query.bind(&message.id);
    }
    let mut by_message: HashMap<String, Vec<ReactionRecord>> = HashMap::new();
    for row in query.fetch_all(&mut *conn).await? {
        by_message
            .entry(row.message_id)
            .or_default()
            .push(row.reaction);
    }
    for message in messages {
        message.reactions = by_message.remove(&message.id).unwrap_or_default();
    }
    Ok(())
}

/// Loads members and last messages for listed conversations.
async fn complete(
    conn: &mut SqliteConnection,
    rows: Vec<ConversationRow>,
) -> Result<Vec<ConversationRecord>, StorageError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT m.conversation_id, m.status, m.last_read_id, \
                u.id, u.username, u.display_name, u.avatar_path \
         FROM conversation_members m JOIN users u ON u.id = m.user_id \
         WHERE m.conversation_id IN ({}) ORDER BY m.joined_at, u.id",
        placeholders(1, rows.len())
    );
    let mut query = sqlx::query_as::<_, MemberRow>(&sql);
    for row in &rows {
        query = query.bind(&row.id);
    }
    let mut members: HashMap<String, Vec<MemberRecord>> = HashMap::new();
    for row in query.fetch_all(&mut *conn).await? {
        members
            .entry(row.conversation_id)
            .or_default()
            .push(MemberRecord {
                user: row.user,
                status: MemberStatus::parse(&row.status),
                last_read_id: row.last_read_id,
            });
    }

    let last_ids: Vec<&String> = rows
        .iter()
        .filter_map(|row| row.last_message_id.as_ref())
        .collect();
    let mut last_messages: HashMap<String, MessageRecord> = HashMap::new();
    if !last_ids.is_empty() {
        let sql = format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages WHERE id IN ({})",
            placeholders(1, last_ids.len())
        );
        let mut query = sqlx::query_as::<_, MessageRow>(&sql);
        for id in &last_ids {
            query = query.bind(*id);
        }
        for row in query.fetch_all(&mut *conn).await? {
            last_messages.insert(row.id.clone(), row.into());
        }
    }

    Ok(rows
        .into_iter()
        .map(|row| ConversationRecord {
            members: members.remove(&row.id).unwrap_or_default(),
            last_message: row
                .last_message_id
                .as_ref()
                .and_then(|id| last_messages.remove(id)),
            kind: if row.kind == "group" {
                ConversationKind::Group
            } else {
                ConversationKind::Direct
            },
            id: row.id,
            title: row.title,
            created_at: row.created_at,
            status: MemberStatus::parse(&row.status),
            last_read_id: row.last_read_id,
            unread_count: row.unread_count,
            blocked: row.blocked,
            sort_key: row.sort_key,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::join_names;

    #[test]
    fn names_read_naturally() {
        let names = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(join_names(&names(&["Ada"])), "Ada");
        assert_eq!(join_names(&names(&["Ada", "Bob"])), "Ada and Bob");
        assert_eq!(
            join_names(&names(&["Ada", "Bob", "Cyd"])),
            "Ada, Bob and Cyd"
        );
    }
}
