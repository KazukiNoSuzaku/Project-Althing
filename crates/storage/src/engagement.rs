//! Likes, reposts and bookmarks.

use althing_domain::{ids::ReactionId, time::now_ms};
use serde_json::json;
use sqlx::SqliteConnection;

use crate::{Db, StorageError, outbox, posts::bump};

/// A way of engaging with a post that's either on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaction {
    Like,
    Repost,
    /// Private: no counter, no event.
    Bookmark,
}

impl Reaction {
    fn table(self) -> &'static str {
        match self {
            Self::Like => "likes",
            Self::Repost => "reposts",
            Self::Bookmark => "bookmarks",
        }
    }

    fn counter(self) -> Option<&'static str> {
        match self {
            Self::Like => Some("like_count"),
            Self::Repost => Some("repost_count"),
            Self::Bookmark => None,
        }
    }

    fn event(self) -> Option<&'static str> {
        match self {
            Self::Like => Some("like.created"),
            Self::Repost => Some("repost.created"),
            Self::Bookmark => None,
        }
    }
}

/// A post's counters and the viewer's own engagement, after a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::FromRow)]
pub struct Engagement {
    pub reply_count: i64,
    pub like_count: i64,
    pub repost_count: i64,
    pub quote_count: i64,
    pub liked: bool,
    pub reposted: bool,
    pub bookmarked: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ReactError {
    /// Missing, deleted, or hidden from the user by a block.
    #[error("post not found")]
    NotFound,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Repository for likes, reposts and bookmarks. Obtain with [`Db::engagement`].
pub struct Engagements<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn engagement(&self) -> Engagements<'_> {
        Engagements { db: self }
    }
}

impl Engagements<'_> {
    /// Turns `reaction` on or off for `user_id` on `post_id`. Idempotent:
    /// liking twice counts once. The counter changes in the same transaction
    /// as the row, so it can never drift.
    pub async fn set(
        &self,
        user_id: &str,
        post_id: &str,
        reaction: Reaction,
        on: bool,
    ) -> Result<Engagement, ReactError> {
        let (user_id, post_id) = (user_id.to_owned(), post_id.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    let author = visible_author(conn, &user_id, &post_id).await?;
                    let table = reaction.table();

                    let insert = format!(
                        "INSERT OR IGNORE INTO {table} (id, user_id, post_id, created_at) VALUES (?, ?, ?, ?)"
                    );
                    let delete = format!("DELETE FROM {table} WHERE user_id = ? AND post_id = ?");
                    let changed = if on {
                        sqlx::query(&insert)
                        .bind(ReactionId::new().to_string())
                        .bind(&user_id)
                        .bind(&post_id)
                        .bind(now_ms())
                    } else {
                        sqlx::query(&delete)
                        .bind(&user_id)
                        .bind(&post_id)
                    }
                    .execute(&mut *conn)
                    .await
                    .map_err(StorageError::from)?
                    .rows_affected()
                        == 1;

                    if changed {
                        if let Some(counter) = reaction.counter() {
                            bump(conn, counter, &post_id, if on { 1 } else { -1 }).await?;
                        }
                        if on && let Some(kind) = reaction.event() {
                            outbox::record(
                                conn,
                                kind,
                                json!({ "user_id": user_id, "post_id": post_id, "author_id": author }),
                            )
                            .await?;
                        }
                    }

                    Ok(engagement(conn, &user_id, &post_id).await?)
                })
            })
            .await
    }
}

/// The post's author, if `user_id` may engage with it.
async fn visible_author(
    conn: &mut SqliteConnection,
    user_id: &str,
    post_id: &str,
) -> Result<String, ReactError> {
    sqlx::query_scalar(
        "SELECT p.author_id FROM posts p WHERE p.id = ?2 AND p.deleted_at IS NULL \
         AND NOT EXISTS (SELECT 1 FROM blocks b WHERE (b.blocker_id = ?1 AND b.blocked_id = p.author_id) \
                         OR (b.blocker_id = p.author_id AND b.blocked_id = ?1))",
    )
    .bind(user_id)
    .bind(post_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(StorageError::from)?
    .ok_or(ReactError::NotFound)
}

async fn engagement(
    conn: &mut SqliteConnection,
    user_id: &str,
    post_id: &str,
) -> Result<Engagement, StorageError> {
    Ok(sqlx::query_as(
        "SELECT reply_count, like_count, repost_count, quote_count, \
                EXISTS (SELECT 1 FROM likes WHERE user_id = ?1 AND post_id = ?2) AS liked, \
                EXISTS (SELECT 1 FROM reposts WHERE user_id = ?1 AND post_id = ?2) AS reposted, \
                EXISTS (SELECT 1 FROM bookmarks WHERE user_id = ?1 AND post_id = ?2) AS bookmarked \
         FROM posts WHERE id = ?2",
    )
    .bind(user_id)
    .bind(post_id)
    .fetch_one(conn)
    .await?)
}
