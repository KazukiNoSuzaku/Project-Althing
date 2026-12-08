//! Notifications: written by handling outbox events, read as grouped lists.

use std::collections::{HashMap, HashSet};

use althing_domain::{ids::NotificationId, time::now_ms};
use sqlx::SqliteConnection;

use crate::{
    Db, StorageError,
    outbox::{self, OutboxEvent},
    posts::{CURSOR_START, PostRecord, placeholders},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotificationKind {
    Like,
    Repost,
    Follow,
    Reply,
    Quote,
    Mention,
}

impl NotificationKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Like => "like",
            Self::Repost => "repost",
            Self::Follow => "follow",
            Self::Reply => "reply",
            Self::Quote => "quote",
            Self::Mention => "mention",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "like" => Self::Like,
            "repost" => Self::Repost,
            "follow" => Self::Follow,
            "reply" => Self::Reply,
            "quote" => Self::Quote,
            "mention" => Self::Mention,
            _ => return None,
        })
    }
}

/// Which notifications a list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotificationFilter {
    #[default]
    All,
    /// Replies, quotes and @mentions: people talking to you.
    Mentions,
    Follows,
}

impl NotificationFilter {
    fn sql(self) -> &'static str {
        match self {
            Self::All => "1",
            Self::Mentions => "n.kind IN ('reply', 'quote', 'mention')",
            Self::Follows => "n.kind = 'follow'",
        }
    }
}

/// Someone was notified because of an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    pub recipient_id: String,
    pub notification_id: String,
    pub kind: NotificationKind,
    pub actor_id: String,
}

/// A new top-level post (followers who are online can be told about it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub post_id: String,
    pub author_id: String,
}

/// What handling one outbox event did.
#[derive(Debug, Default)]
pub struct Handled {
    pub deliveries: Vec<Delivery>,
    pub published: Option<Published>,
}

/// Someone in a notification group.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct NotificationActor {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_path: Option<String>,
}

/// A notification group as the recipient sees it.
#[derive(Debug, Clone)]
pub struct NotificationRecord {
    pub id: String,
    pub kind: NotificationKind,
    /// When the group last changed.
    pub updated_at: i64,
    pub read: bool,
    /// The most recent few, newest first.
    pub actors: Vec<NotificationActor>,
    /// Everyone in the group.
    pub actor_count: i64,
    pub post: Option<PostRecord>,
}

#[derive(Debug)]
pub struct NotificationPage {
    pub items: Vec<NotificationRecord>,
    pub next_cursor: Option<String>,
}

#[derive(sqlx::FromRow)]
struct GroupRow {
    id: String,
    kind: String,
    post_id: Option<String>,
    sort_key: String,
    updated_at: i64,
    read: bool,
}

#[derive(sqlx::FromRow)]
struct ActorRow {
    notification_id: String,
    #[sqlx(flatten)]
    actor: NotificationActor,
    total: i64,
}

/// Actors the recipient (`?1`) hasn't blocked and isn't blocked by.
const VISIBLE_ACTOR: &str = "NOT EXISTS (SELECT 1 FROM blocks b \
    WHERE (b.blocker_id = ?1 AND b.blocked_id = a.actor_id) \
       OR (b.blocker_id = a.actor_id AND b.blocked_id = ?1)) \
    AND NOT EXISTS (SELECT 1 FROM mutes m WHERE m.muter_id = ?1 AND m.muted_id = a.actor_id)";

/// How many actors are shown per group ("Ada, Bob and 10 others").
const ACTORS_SHOWN: i64 = 3;

/// The badge shows "99+" past this, so there's no need to count further.
pub const UNREAD_COUNT_CAP: i64 = 100;

/// Repository for notifications. Obtain with [`Db::notifications`].
pub struct Notifications<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn notifications(&self) -> Notifications<'_> {
        Notifications { db: self }
    }
}

impl Notifications<'_> {
    /// Applies an outbox event and marks it processed, in one transaction.
    /// Handling an event a second time does nothing, so it's safe to retry.
    pub async fn handle(&self, event: &OutboxEvent) -> Result<Handled, StorageError> {
        let event = event.clone();
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    let mut handled = Handled::default();
                    if !outbox::claim(conn, &event.id).await? {
                        return Ok(handled);
                    }
                    let field = |name| event.field(name);
                    // Shown as when it happened, even if handled later.
                    let at = event.created_at;
                    match event.kind.as_str() {
                        kind @ ("like.created" | "repost.created") => {
                            let kind = if kind == "like.created" {
                                NotificationKind::Like
                            } else {
                                NotificationKind::Repost
                            };
                            if let (Some(actor), Some(post), Some(author)) =
                                (field("user_id"), field("post_id"), field("author_id"))
                            {
                                handled.deliveries.extend(
                                    notify(conn, &author, &actor, kind, Some(&post), at).await?,
                                );
                            }
                        }
                        "follow.created" => {
                            if let (Some(follower), Some(followee)) =
                                (field("follower_id"), field("followee_id"))
                            {
                                handled.deliveries.extend(
                                    notify(
                                        conn,
                                        &followee,
                                        &follower,
                                        NotificationKind::Follow,
                                        None,
                                        at,
                                    )
                                    .await?,
                                );
                            }
                        }
                        "post.created" => {
                            if let Some(post) = field("post_id") {
                                post_created(conn, &post, at, &mut handled).await?;
                            }
                        }
                        "post.deleted" => {
                            if let Some(post) = field("post_id") {
                                sqlx::query("DELETE FROM notifications WHERE post_id = ?")
                                    .bind(post)
                                    .execute(&mut *conn)
                                    .await?;
                            }
                        }
                        _ => {} // nothing to notify about
                    }
                    Ok(handled)
                })
            })
            .await
    }

    /// A page of `recipient`'s notifications, most recently active first.
    pub async fn list(
        &self,
        recipient: &str,
        filter: NotificationFilter,
        before: Option<&str>,
        limit: u32,
    ) -> Result<NotificationPage, StorageError> {
        let sql = format!(
            "SELECT n.id, n.kind, n.post_id, n.sort_key, n.updated_at, n.read_at IS NOT NULL AS read \
             FROM notifications n \
             WHERE n.recipient_id = ?1 AND n.sort_key < ?2 AND {} \
               AND EXISTS (SELECT 1 FROM notification_actors a WHERE a.notification_id = n.id AND {VISIBLE_ACTOR}) \
             ORDER BY n.sort_key DESC LIMIT ?3",
            filter.sql()
        );
        let mut groups: Vec<GroupRow> = sqlx::query_as(&sql)
            .bind(recipient)
            .bind(before.unwrap_or(CURSOR_START))
            .bind(i64::from(limit) + 1)
            .fetch_all(self.db.read())
            .await?;
        let next_cursor = if groups.len() > limit as usize {
            groups.truncate(limit as usize);
            groups.last().map(|g| g.sort_key.clone())
        } else {
            None
        };

        let mut actors = self.actors(recipient, &groups).await?;
        let post_ids: Vec<String> = groups.iter().filter_map(|g| g.post_id.clone()).collect();
        let posts: HashMap<String, PostRecord> = self
            .db
            .posts()
            .get_many(recipient, &post_ids)
            .await?
            .into_iter()
            .map(|post| (post.id.clone(), post))
            .collect();

        let items = groups
            .into_iter()
            .filter_map(|group| {
                let kind = NotificationKind::parse(&group.kind)?;
                let (actors, actor_count) = actors.remove(&group.id)?;
                // A notification about a post the recipient can't see is
                // dropped. (Several groups can share a post: cloned, not taken.)
                let post = match &group.post_id {
                    Some(id) => Some(posts.get(id).filter(|p| p.deleted_at.is_none())?.clone()),
                    None => None,
                };
                Some(NotificationRecord {
                    id: group.id,
                    kind,
                    updated_at: group.updated_at,
                    read: group.read,
                    actors,
                    actor_count,
                    post,
                })
            })
            .collect();
        Ok(NotificationPage { items, next_cursor })
    }

    /// The first few actors of each group, and how many there are.
    async fn actors(
        &self,
        recipient: &str,
        groups: &[GroupRow],
    ) -> Result<HashMap<String, (Vec<NotificationActor>, i64)>, StorageError> {
        let mut by_group: HashMap<String, (Vec<NotificationActor>, i64)> = HashMap::new();
        if groups.is_empty() {
            return Ok(by_group);
        }
        let sql = format!(
            "SELECT notification_id, id, username, display_name, avatar_path, total FROM ( \
                SELECT a.notification_id, u.id, u.username, u.display_name, u.avatar_path, \
                       ROW_NUMBER() OVER (PARTITION BY a.notification_id ORDER BY a.sort_key DESC) AS rank, \
                       COUNT(*) OVER (PARTITION BY a.notification_id) AS total \
                FROM notification_actors a JOIN users u ON u.id = a.actor_id \
                WHERE a.notification_id IN ({}) AND {VISIBLE_ACTOR} \
             ) WHERE rank <= ?{} ORDER BY notification_id, rank",
            placeholders(2, groups.len()),
            groups.len() + 2
        );
        let mut query = sqlx::query_as::<_, ActorRow>(&sql).bind(recipient);
        for group in groups {
            query = query.bind(&group.id);
        }
        for row in query.bind(ACTORS_SHOWN).fetch_all(self.db.read()).await? {
            let entry = by_group.entry(row.notification_id).or_default();
            entry.0.push(row.actor);
            entry.1 = row.total;
        }
        Ok(by_group)
    }

    /// Unread groups, counted up to [`UNREAD_COUNT_CAP`].
    pub async fn unread_count(&self, recipient: &str) -> Result<i64, StorageError> {
        let sql = format!(
            "SELECT COUNT(*) FROM (SELECT 1 FROM notifications n \
             WHERE n.recipient_id = ?1 AND n.read_at IS NULL \
               AND EXISTS (SELECT 1 FROM notification_actors a WHERE a.notification_id = n.id AND {VISIBLE_ACTOR}) \
             LIMIT ?2)"
        );
        Ok(sqlx::query_scalar(&sql)
            .bind(recipient)
            .bind(UNREAD_COUNT_CAP)
            .fetch_one(self.db.read())
            .await?)
    }

    /// Marks every notification of `recipient` read. Returns how many changed.
    pub async fn mark_all_read(&self, recipient: &str) -> Result<u64, StorageError> {
        let recipient = recipient.to_owned();
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    Ok(sqlx::query(
                        "UPDATE notifications SET read_at = ? WHERE recipient_id = ? AND read_at IS NULL",
                    )
                    .bind(now_ms())
                    .bind(recipient)
                    .execute(&mut *conn)
                    .await?
                    .rows_affected())
                })
            })
            .await
    }
}

/// Replies, quotes and mentions in a new post; reports it if it's top-level.
async fn post_created(
    conn: &mut SqliteConnection,
    post_id: &str,
    at: i64,
    handled: &mut Handled,
) -> Result<(), StorageError> {
    type Row = (String, Option<String>, Option<String>, Option<i64>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT author_id, reply_to_id, quote_of_id, deleted_at FROM posts WHERE id = ?",
    )
    .bind(post_id)
    .fetch_optional(&mut *conn)
    .await?;
    // Deleted before we got to it: nothing to say.
    let Some((author, reply_to, quote_of, None)) = row else {
        return Ok(());
    };

    // Each person hears about the post once, for the most specific reason.
    let mut told: HashSet<String> = HashSet::from([author.clone()]);
    let author_of = |id: String| {
        sqlx::query_scalar::<_, String>("SELECT author_id FROM posts WHERE id = ?").bind(id)
    };
    let mut targets: Vec<(String, NotificationKind)> = Vec::new();
    if let Some(parent) = &reply_to
        && let Some(parent_author) = author_of(parent.clone()).fetch_optional(&mut *conn).await?
    {
        targets.push((parent_author, NotificationKind::Reply));
    }
    if let Some(quoted) = quote_of
        && let Some(quoted_author) = author_of(quoted).fetch_optional(&mut *conn).await?
    {
        targets.push((quoted_author, NotificationKind::Quote));
    }
    let mentioned: Vec<String> =
        sqlx::query_scalar("SELECT user_id FROM mentions WHERE post_id = ?")
            .bind(post_id)
            .fetch_all(&mut *conn)
            .await?;
    targets.extend(
        mentioned
            .into_iter()
            .map(|user| (user, NotificationKind::Mention)),
    );

    for (recipient, kind) in targets {
        if told.insert(recipient.clone()) {
            handled
                .deliveries
                .extend(notify(conn, &recipient, &author, kind, Some(post_id), at).await?);
        }
    }
    if reply_to.is_none() {
        handled.published = Some(Published {
            post_id: post_id.to_owned(),
            author_id: author,
        });
    }
    Ok(())
}

/// Adds `actor` to `recipient`'s unread group for this activity (starting one
/// if needed) and moves it to the top. Nothing happens for your own activity,
/// across a block, from someone you mute, or if `actor` already did this
/// (unlike, like again).
async fn notify(
    conn: &mut SqliteConnection,
    recipient: &str,
    actor: &str,
    kind: NotificationKind,
    post: Option<&str>,
    at: i64,
) -> Result<Option<Delivery>, StorageError> {
    if recipient == actor {
        return Ok(None);
    }
    let group_key = match post {
        Some(post) => format!("{}:{post}", kind.as_str()),
        None => kind.as_str().to_owned(),
    };
    let skip: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM blocks \
             WHERE (blocker_id = ?1 AND blocked_id = ?2) OR (blocker_id = ?2 AND blocked_id = ?1)) \
         OR EXISTS (SELECT 1 FROM mutes WHERE muter_id = ?1 AND muted_id = ?2) \
         OR EXISTS (SELECT 1 FROM notifications n JOIN notification_actors a ON a.notification_id = n.id \
             WHERE n.recipient_id = ?1 AND n.group_key = ?3 AND a.actor_id = ?2)",
    )
    .bind(recipient)
    .bind(actor)
    .bind(&group_key)
    .fetch_one(&mut *conn)
    .await?;
    if skip {
        return Ok(None);
    }

    let sort_key = NotificationId::new().to_string();
    let notification_id: String = sqlx::query_scalar(
        "INSERT INTO notifications (id, recipient_id, kind, post_id, group_key, sort_key, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?1, ?6) \
         ON CONFLICT (recipient_id, group_key) WHERE read_at IS NULL \
         DO UPDATE SET sort_key = excluded.sort_key, updated_at = MAX(updated_at, excluded.updated_at) \
         RETURNING id",
    )
    .bind(&sort_key)
    .bind(recipient)
    .bind(kind.as_str())
    .bind(post)
    .bind(&group_key)
    .bind(at)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO notification_actors (notification_id, actor_id, sort_key, created_at) \
         VALUES (?, ?, ?, ?)",
    )
    .bind(&notification_id)
    .bind(actor)
    .bind(&sort_key)
    .bind(at)
    .execute(&mut *conn)
    .await?;

    Ok(Some(Delivery {
        recipient_id: recipient.to_owned(),
        notification_id,
        kind,
        actor_id: actor.to_owned(),
    }))
}
