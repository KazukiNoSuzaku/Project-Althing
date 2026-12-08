//! Discovery: hashtags, and the rows the search index and the analytics
//! snapshot are built from.
//!
//! Hashtags are written with their post (see [`tag_post`]), so the hashtag
//! timeline and autocomplete are plain SQLite reads. Search and trends live in
//! other crates; this module only hands them data, page by page.

use althing_domain::{post::extract_hashtags, time::now_ms};
use sqlx::SqliteConnection;

use crate::{Db, StorageError};

/// A hashtag and how many posts carry it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct HashtagRecord {
    pub tag: String,
    pub post_count: i64,
}

/// What the search index stores about a post.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PostDoc {
    pub id: String,
    pub author_id: String,
    pub body: String,
    pub created_at: i64,
    pub is_reply: bool,
}

impl PostDoc {
    #[must_use]
    pub fn hashtags(&self) -> Vec<String> {
        extract_hashtags(&self.body)
    }
}

/// What the search index stores about an account.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UserDoc {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub bio: String,
    pub followers: i64,
}

/// A post, for the analytics snapshot.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PostRow {
    pub id: String,
    pub author_id: String,
    pub created_at: i64,
    pub is_reply: bool,
}

/// A use of a hashtag, for the analytics snapshot.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct HashtagUse {
    pub tag: String,
    pub post_id: String,
    pub created_at: i64,
}

/// A like, for the analytics snapshot.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LikeRow {
    pub id: String,
    pub user_id: String,
    pub post_id: String,
    pub created_at: i64,
}

/// A follow, for the analytics snapshot.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct FollowRow {
    pub follower_id: String,
    pub followee_id: String,
}

/// Records `tags` on a new post. Call inside the transaction that writes it.
pub(crate) async fn tag_post(
    conn: &mut SqliteConnection,
    post_id: &str,
    tags: &[String],
    created_at: i64,
) -> Result<(), StorageError> {
    for tag in tags {
        let added = sqlx::query(
            "INSERT OR IGNORE INTO post_hashtags (tag, post_id, created_at) VALUES (?, ?, ?)",
        )
        .bind(tag)
        .bind(post_id)
        .bind(created_at)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if added == 1 {
            sqlx::query(
                "INSERT INTO hashtags (tag, post_count, last_used_at) VALUES (?1, 1, ?2) \
                 ON CONFLICT (tag) DO UPDATE SET post_count = post_count + 1, \
                 last_used_at = MAX(last_used_at, excluded.last_used_at)",
            )
            .bind(tag)
            .bind(created_at)
            .execute(&mut *conn)
            .await?;
        }
    }
    Ok(())
}

/// Removes a deleted post's hashtags (and hashtags nothing uses any more).
pub(crate) async fn untag_post(
    conn: &mut SqliteConnection,
    post_id: &str,
) -> Result<(), StorageError> {
    let tags: Vec<String> =
        sqlx::query_scalar("DELETE FROM post_hashtags WHERE post_id = ? RETURNING tag")
            .bind(post_id)
            .fetch_all(&mut *conn)
            .await?;
    for tag in tags {
        sqlx::query("UPDATE hashtags SET post_count = post_count - 1 WHERE tag = ?")
            .bind(&tag)
            .execute(&mut *conn)
            .await?;
        sqlx::query("DELETE FROM hashtags WHERE tag = ? AND post_count <= 0")
            .bind(&tag)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Repository for discovery data. Obtain with [`Db::discovery`].
pub struct Discovery<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn discovery(&self) -> Discovery<'_> {
        Discovery { db: self }
    }
}

/// Upper bound for a prefix range: sorts after every string starting with it.
fn prefix_end(prefix: &str) -> String {
    format!("{prefix}\u{10FFFF}")
}

impl Discovery<'_> {
    /// Hashtags starting with `prefix` (lowercase, no '#'), most used first.
    pub async fn hashtags(
        &self,
        prefix: &str,
        limit: u32,
    ) -> Result<Vec<HashtagRecord>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT tag, post_count FROM hashtags WHERE tag >= ?1 AND tag < ?2 \
             ORDER BY post_count DESC, tag LIMIT ?3",
        )
        .bind(prefix)
        .bind(prefix_end(prefix))
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// One hashtag (`None` if no post carries it).
    pub async fn hashtag(&self, tag: &str) -> Result<Option<HashtagRecord>, StorageError> {
        Ok(
            sqlx::query_as("SELECT tag, post_count FROM hashtags WHERE tag = ?")
                .bind(tag)
                .fetch_optional(self.db.read())
                .await?,
        )
    }

    /// Several hashtags' counts, for decorating trends (missing ones skipped).
    pub async fn hashtags_by_name(
        &self,
        tags: &[String],
    ) -> Result<Vec<HashtagRecord>, StorageError> {
        if tags.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT tag, post_count FROM hashtags WHERE tag IN ({})",
            crate::posts::placeholders(1, tags.len())
        );
        let mut query = sqlx::query_as(&sql);
        for tag in tags {
            query = query.bind(tag);
        }
        Ok(query.fetch_all(self.db.read()).await?)
    }

    // --- one-off jobs ---------------------------------------------------

    /// Whether the one-off job `name` still has to run.
    pub async fn task_pending(&self, name: &str) -> Result<bool, StorageError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM maintenance_tasks WHERE name = ? AND done_at IS NULL)",
        )
        .bind(name)
        .fetch_one(self.db.read())
        .await?)
    }

    /// Extracts the hashtags of every post written before hashtags were
    /// recorded, then recounts them. Resumable (it only adds what's
    /// missing) and harmless to run twice. Returns how many posts it read.
    pub async fn backfill_hashtags(&self) -> Result<u64, StorageError> {
        const BATCH: u32 = 5_000;
        let mut after = String::new();
        let mut read = 0_u64;
        loop {
            let posts: Vec<(String, String, i64)> = sqlx::query_as(
                "SELECT id, body, created_at FROM posts \
                 WHERE id > ? AND deleted_at IS NULL ORDER BY id LIMIT ?",
            )
            .bind(&after)
            .bind(BATCH)
            .fetch_all(self.db.read())
            .await?;
            let Some((last, _, _)) = posts.last() else {
                break;
            };
            after.clone_from(last);
            read += posts.len() as u64;
            let rows: Vec<(String, String, i64)> = posts
                .into_iter()
                .flat_map(|(id, body, at)| {
                    extract_hashtags(&body)
                        .into_iter()
                        .map(move |tag| (tag, id.clone(), at))
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            self.db
                .writer()
                .transaction(move |conn| {
                    Box::pin(async move {
                        for (tag, post_id, at) in rows {
                            sqlx::query(
                                "INSERT OR IGNORE INTO post_hashtags (tag, post_id, created_at) \
                                 SELECT ?1, ?2, ?3 WHERE EXISTS \
                                 (SELECT 1 FROM posts WHERE id = ?2 AND deleted_at IS NULL)",
                            )
                            .bind(tag)
                            .bind(post_id)
                            .bind(at)
                            .execute(&mut *conn)
                            .await?;
                        }
                        Ok(())
                    })
                })
                .await?;
        }

        // Recount from the source of truth, in the same transaction that
        // marks the job done (new posts can't slip in between: one writer).
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query("DELETE FROM hashtags")
                        .execute(&mut *conn)
                        .await?;
                    sqlx::query(
                        "INSERT INTO hashtags (tag, post_count, last_used_at) \
                         SELECT tag, COUNT(*), MAX(created_at) FROM post_hashtags GROUP BY tag",
                    )
                    .execute(&mut *conn)
                    .await?;
                    sqlx::query(
                        "UPDATE maintenance_tasks SET done_at = ? WHERE name = 'backfill_hashtags'",
                    )
                    .bind(now_ms())
                    .execute(&mut *conn)
                    .await?;
                    Ok(())
                })
            })
            .await?;
        Ok(read)
    }

    // --- search index feed ----------------------------------------------

    /// Live posts after `after` (by ID), for building the index from scratch.
    pub async fn post_docs_after(
        &self,
        after: &str,
        limit: u32,
    ) -> Result<Vec<PostDoc>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT id, author_id, body, created_at, reply_to_id IS NOT NULL AS is_reply \
             FROM posts WHERE id > ? AND deleted_at IS NULL ORDER BY id LIMIT ?",
        )
        .bind(after)
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// One live post (`None` if it was deleted since).
    pub async fn post_doc(&self, id: &str) -> Result<Option<PostDoc>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT id, author_id, body, created_at, reply_to_id IS NOT NULL AS is_reply \
             FROM posts WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(self.db.read())
        .await?)
    }

    /// Accounts after `after` (by ID), for building the index from scratch.
    pub async fn user_docs_after(
        &self,
        after: &str,
        limit: u32,
    ) -> Result<Vec<UserDoc>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT u.id, u.username, u.display_name, u.bio, \
                    (SELECT COUNT(*) FROM follows f WHERE f.followee_id = u.id) AS followers \
             FROM users u WHERE u.id > ? ORDER BY u.id LIMIT ?",
        )
        .bind(after)
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    pub async fn user_doc(&self, id: &str) -> Result<Option<UserDoc>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT u.id, u.username, u.display_name, u.bio, \
                    (SELECT COUNT(*) FROM follows f WHERE f.followee_id = u.id) AS followers \
             FROM users u WHERE u.id = ?",
        )
        .bind(id)
        .fetch_optional(self.db.read())
        .await?)
    }

    // --- analytics export -------------------------------------------------
    // Keyset pages, so a snapshot never holds a long read transaction open.

    /// Live posts after `after` (by ID).
    pub async fn export_posts(
        &self,
        after: &str,
        limit: u32,
    ) -> Result<Vec<PostRow>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT id, author_id, created_at, reply_to_id IS NOT NULL AS is_reply \
             FROM posts WHERE id > ? AND deleted_at IS NULL ORDER BY id LIMIT ?",
        )
        .bind(after)
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// Likes with IDs after `after` (pass a [`ulid_floor`] to start at a
    /// point in time), oldest first: a range scan of the likes' ID index.
    ///
    /// [`ulid_floor`]: althing_domain::ids::ulid_floor
    pub async fn export_likes(
        &self,
        after: &str,
        limit: u32,
    ) -> Result<Vec<LikeRow>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT id, user_id, post_id, created_at FROM likes WHERE id > ? ORDER BY id LIMIT ?",
        )
        .bind(after)
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// Hashtag uses after `(tag, post_id)`.
    pub async fn export_hashtag_uses(
        &self,
        after: (&str, &str),
        limit: u32,
    ) -> Result<Vec<HashtagUse>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT tag, post_id, created_at FROM post_hashtags \
             WHERE (tag, post_id) > (?, ?) ORDER BY tag, post_id LIMIT ?",
        )
        .bind(after.0)
        .bind(after.1)
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// Follows after `(follower_id, followee_id)`.
    pub async fn export_follows(
        &self,
        after: (&str, &str),
        limit: u32,
    ) -> Result<Vec<FollowRow>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT follower_id, followee_id FROM follows \
             WHERE (follower_id, followee_id) > (?, ?) ORDER BY follower_id, followee_id LIMIT ?",
        )
        .bind(after.0)
        .bind(after.1)
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    // --- filtering suggestions --------------------------------------------

    /// Of `candidates`, the accounts `viewer` could be shown as a suggestion:
    /// not themselves, not already followed, no block either way. Keeps
    /// the given order.
    pub async fn suggestable(
        &self,
        viewer: &str,
        candidates: &[String],
    ) -> Result<Vec<String>, StorageError> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT u.id FROM users u WHERE u.id IN ({}) AND u.id <> ?1 \
             AND NOT EXISTS (SELECT 1 FROM follows f WHERE f.follower_id = ?1 AND f.followee_id = u.id) \
             AND NOT EXISTS (SELECT 1 FROM blocks b WHERE (b.blocker_id = ?1 AND b.blocked_id = u.id) \
                                                   OR (b.blocker_id = u.id AND b.blocked_id = ?1))",
            crate::posts::placeholders(2, candidates.len())
        );
        let mut query = sqlx::query_scalar::<_, String>(&sql).bind(viewer);
        for id in candidates {
            query = query.bind(id);
        }
        let allowed: std::collections::HashSet<String> =
            query.fetch_all(self.db.read()).await?.into_iter().collect();
        Ok(candidates
            .iter()
            .filter(|id| allowed.contains(*id))
            .cloned()
            .collect())
    }
}
