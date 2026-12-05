//! Posts, replies and threads.

use std::collections::HashMap;

use althing_domain::{
    ids::PostId,
    post::{AltText, PostBody},
    time::now_ms,
};
use serde_json::json;
use sqlx::SqliteConnection;

use crate::{
    Db, StorageError,
    media::{MEDIA_COLUMNS, MediaRecord},
    outbox,
};

/// A post joined with what's needed to show it: author, the username it
/// replies to, its reply count and its images.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PostRecord {
    pub id: String,
    pub author_id: String,
    pub body: String,
    pub reply_to_id: Option<String>,
    pub root_id: String,
    pub created_at: i64,
    /// Set on tombstones: deleted posts kept because they have replies.
    pub deleted_at: Option<i64>,
    pub author_username: String,
    pub author_display_name: String,
    pub author_avatar_path: Option<String>,
    pub reply_to_username: Option<String>,
    pub reply_count: i64,
    #[sqlx(skip)]
    pub media: Vec<MediaRecord>,
}

/// One post of a thread being written.
pub struct NewPost {
    pub body: PostBody,
    /// Uploaded media IDs (owned by the author, not yet attached) and their
    /// descriptions, in display order.
    pub media: Vec<(String, AltText)>,
    /// Lowercase usernames mentioned in the body.
    pub mentions: Vec<String>,
}

/// A post with its context, for the post page.
#[derive(Debug)]
pub struct Thread {
    /// From the top of the conversation down to the post's parent.
    pub ancestors: Vec<PostRecord>,
    pub post: PostRecord,
    /// The author's own follow-up posts (a thread written in one go).
    pub continuation: Vec<PostRecord>,
    /// Replies from everyone else (and the author's other replies), oldest first.
    pub replies: Vec<PostRecord>,
}

/// Which posts a timeline shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timeline<'a> {
    /// A profile's top-level posts.
    AuthorPosts(&'a str),
    /// A profile's replies.
    AuthorReplies(&'a str),
    /// A profile's posts with images.
    AuthorMedia(&'a str),
    /// The viewer's and followed accounts' posts, plus replies within that circle.
    Following,
    /// Every top-level post, newest first.
    Latest,
}

#[derive(Debug, thiserror::Error)]
pub enum CreatePostError {
    #[error("the post being replied to doesn't exist")]
    ParentNotFound,
    #[error("one of the two accounts blocks the other")]
    Blocked,
    #[error("an image in post {post} wasn't found")]
    MediaNotFound { post: usize },
    #[error(transparent)]
    Storage(#[from] StorageError),
}

#[derive(Debug, thiserror::Error)]
pub enum DeletePostError {
    #[error("post not found")]
    NotFound,
    #[error("not the author")]
    NotAuthor,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Columns and joins shared by every post query. `?1` is always the viewer's
/// user ID (empty when logged out).
const POST_SELECT: &str = "\
    SELECT p.id, p.author_id, p.body, p.reply_to_id, p.root_id, p.created_at, p.deleted_at, \
           u.username AS author_username, u.display_name AS author_display_name, \
           u.avatar_path AS author_avatar_path, pu.username AS reply_to_username, \
           (SELECT COUNT(*) FROM posts r WHERE r.reply_to_id = p.id AND r.deleted_at IS NULL) AS reply_count \
    FROM posts p \
    JOIN users u ON u.id = p.author_id \
    LEFT JOIN posts pp ON pp.id = p.reply_to_id \
    LEFT JOIN users pu ON pu.id = pp.author_id";

/// Hides posts between the viewer (`?1`) and anyone either of them blocks.
const VISIBLE: &str = "NOT EXISTS (SELECT 1 FROM blocks b \
    WHERE (b.blocker_id = ?1 AND b.blocked_id = p.author_id) \
       OR (b.blocker_id = p.author_id AND b.blocked_id = ?1))";

/// A tombstone is only worth showing if something still hangs off it.
const NOT_EMPTY_TOMBSTONE: &str = "(p.deleted_at IS NULL OR EXISTS \
    (SELECT 1 FROM posts r WHERE r.reply_to_id = p.id AND r.deleted_at IS NULL))";

/// Sorts after every ULID, so "no cursor" means "from the newest".
const CURSOR_START: &str = "~";

/// Deepest conversation the post page walks up.
const MAX_ANCESTORS: i64 = 100;

/// Repository for `posts`. Obtain with [`Db::posts`].
pub struct Posts<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn posts(&self) -> Posts<'_> {
        Posts { db: self }
    }
}

impl Posts<'_> {
    /// One post as `viewer` sees it (`None` if missing or hidden by a block).
    /// Tombstones are returned; callers decide how to show them.
    pub async fn get(&self, viewer: &str, id: &str) -> Result<Option<PostRecord>, StorageError> {
        let sql = format!("{POST_SELECT} WHERE p.id = ?2 AND {VISIBLE}");
        let post: Option<PostRecord> = sqlx::query_as(&sql)
            .bind(viewer)
            .bind(id)
            .fetch_optional(self.db.read())
            .await?;
        let Some(post) = post else { return Ok(None) };
        Ok(self.with_media(vec![post]).await?.pop())
    }

    /// Several posts by ID, in the order given (missing ones skipped).
    pub async fn get_many(
        &self,
        viewer: &str,
        ids: &[String],
    ) -> Result<Vec<PostRecord>, StorageError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "{POST_SELECT} WHERE p.id IN ({}) AND {VISIBLE}",
            placeholders(2, ids.len())
        );
        let mut query = sqlx::query_as::<_, PostRecord>(&sql).bind(viewer);
        for id in ids {
            query = query.bind(id);
        }
        let mut by_id: HashMap<String, PostRecord> = query
            .fetch_all(self.db.read())
            .await?
            .into_iter()
            .map(|post| (post.id.clone(), post))
            .collect();
        let ordered = ids.iter().filter_map(|id| by_id.remove(id)).collect();
        self.with_media(ordered).await
    }

    /// A post with its ancestors, the author's continuation and its replies.
    pub async fn thread(&self, viewer: &str, id: &str) -> Result<Option<Thread>, StorageError> {
        let Some(post) = self.get(viewer, id).await? else {
            return Ok(None);
        };

        let ancestors_sql = format!(
            "WITH RECURSIVE chain(id, depth) AS ( \
                 SELECT reply_to_id, 1 FROM posts WHERE id = ?2 \
                 UNION ALL \
                 SELECT p.reply_to_id, chain.depth + 1 FROM posts p JOIN chain ON p.id = chain.id \
                 WHERE p.reply_to_id IS NOT NULL AND chain.depth < ?3 \
             ) \
             {POST_SELECT} JOIN chain c ON c.id = p.id WHERE {VISIBLE} ORDER BY c.depth DESC"
        );
        let ancestors: Vec<PostRecord> = sqlx::query_as(&ancestors_sql)
            .bind(viewer)
            .bind(id)
            .bind(MAX_ANCESTORS)
            .fetch_all(self.db.read())
            .await?;

        // Follow the author's earliest self-reply, then its earliest
        // self-reply, and so on: that's the rest of their thread.
        let continuation = if post.deleted_at.is_some() {
            Vec::new()
        } else {
            let sql = format!(
                "WITH RECURSIVE cont(id, depth) AS ( \
                     SELECT ?2, 0 \
                     UNION ALL \
                     SELECT (SELECT r.id FROM posts r \
                             WHERE r.reply_to_id = cont.id AND r.author_id = ?3 AND r.deleted_at IS NULL \
                             ORDER BY r.id LIMIT 1), cont.depth + 1 \
                     FROM cont WHERE cont.id IS NOT NULL AND cont.depth < ?4 \
                 ) \
                 {POST_SELECT} JOIN cont c ON c.id = p.id WHERE c.depth > 0 AND {VISIBLE} ORDER BY c.depth"
            );
            sqlx::query_as::<_, PostRecord>(&sql)
                .bind(viewer)
                .bind(id)
                .bind(&post.author_id)
                .bind(i64::try_from(althing_domain::post::MAX_POSTS_PER_THREAD).unwrap_or(25))
                .fetch_all(self.db.read())
                .await?
        };

        // Replies to the post or to any part of the continuation, except the
        // continuation itself.
        let mut parents: Vec<&str> = vec![id];
        parents.extend(continuation.iter().map(|p| p.id.as_str()));
        let replies_sql = format!(
            "{POST_SELECT} WHERE p.reply_to_id IN ({}) AND {VISIBLE} AND {NOT_EMPTY_TOMBSTONE} \
             ORDER BY p.id LIMIT 300",
            placeholders(2, parents.len())
        );
        let mut query = sqlx::query_as::<_, PostRecord>(&replies_sql).bind(viewer);
        for parent in &parents {
            query = query.bind(*parent);
        }
        let replies: Vec<PostRecord> = query
            .fetch_all(self.db.read())
            .await?
            .into_iter()
            .filter(|reply| !continuation.iter().any(|c| c.id == reply.id))
            .collect();

        // Load every image in one query, then split the list back up.
        let (n_ancestors, n_continuation) = (ancestors.len(), continuation.len());
        let mut all = ancestors;
        all.push(post);
        all.extend(continuation);
        all.extend(replies);
        let mut all = self.with_media(all).await?.into_iter();

        let ancestors = all.by_ref().take(n_ancestors).collect();
        let Some(post) = all.next() else {
            return Ok(None);
        };
        let continuation = all.by_ref().take(n_continuation).collect();
        let replies = all.collect();
        Ok(Some(Thread {
            ancestors,
            post,
            continuation,
            replies,
        }))
    }

    /// A page of a timeline, newest first. `before` is the last post ID of
    /// the previous page.
    pub async fn timeline(
        &self,
        viewer: &str,
        timeline: Timeline<'_>,
        before: Option<&str>,
        limit: u32,
    ) -> Result<Vec<PostRecord>, StorageError> {
        // ?1 viewer, ?2 cursor, ?3 limit, ?4 author (profile timelines only).
        let (filter, author) = match timeline {
            Timeline::AuthorPosts(author) => {
                ("p.author_id = ?4 AND p.root_id = p.id", Some(author))
            }
            Timeline::AuthorReplies(author) => {
                ("p.author_id = ?4 AND p.root_id <> p.id", Some(author))
            }
            Timeline::AuthorMedia(author) => ("p.author_id = ?4 AND p.has_media = 1", Some(author)),
            Timeline::Following => (
                "(p.author_id = ?1 OR p.author_id IN (SELECT followee_id FROM follows WHERE follower_id = ?1)) \
                 AND (p.reply_to_id IS NULL OR pp.author_id = ?1 \
                      OR pp.author_id IN (SELECT followee_id FROM follows WHERE follower_id = ?1))",
                None,
            ),
            Timeline::Latest => ("p.root_id = p.id", None),
        };
        let sql = format!(
            "{POST_SELECT} WHERE {filter} AND p.deleted_at IS NULL AND {VISIBLE} AND p.id < ?2 \
             ORDER BY p.id DESC LIMIT ?3"
        );
        let mut query = sqlx::query_as::<_, PostRecord>(&sql)
            .bind(viewer)
            .bind(before.unwrap_or(CURSOR_START))
            .bind(limit);
        if let Some(author) = author {
            query = query.bind(author);
        }
        let posts = query.fetch_all(self.db.read()).await?;
        self.with_media(posts).await
    }

    /// Number of live posts (including replies) by `author_id`.
    pub async fn count_by_author(&self, author_id: &str) -> Result<i64, StorageError> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM posts WHERE author_id = ? AND deleted_at IS NULL",
        )
        .bind(author_id)
        .fetch_one(self.db.read())
        .await?)
    }

    /// Writes one post, or a thread of several, atomically. With `reply_to`,
    /// the first post replies to it; each later post replies to the one
    /// before. Returns the new post IDs in order.
    pub async fn create_thread(
        &self,
        author_id: &str,
        reply_to: Option<String>,
        posts: Vec<NewPost>,
    ) -> Result<Vec<String>, CreatePostError> {
        let author_id = author_id.to_owned();
        let ids: Vec<String> = PostId::sequence(posts.len())
            .into_iter()
            .map(|id| id.to_string())
            .collect();

        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    let (mut parent, mut root) = match reply_to {
                        Some(parent_id) => {
                            let root = check_can_reply(conn, &author_id, &parent_id).await?;
                            (Some(parent_id), Some(root))
                        }
                        None => (None, None),
                    };

                    let now = now_ms();
                    for (index, (post, id)) in posts.into_iter().zip(&ids).enumerate() {
                        let root_id = root.clone().unwrap_or_else(|| id.clone());
                        sqlx::query(
                            "INSERT INTO posts (id, author_id, body, reply_to_id, root_id, has_media, created_at) \
                             VALUES (?, ?, ?, ?, ?, ?, ?)",
                        )
                        .bind(id)
                        .bind(&author_id)
                        .bind(post.body.as_str())
                        .bind(&parent)
                        .bind(&root_id)
                        .bind(!post.media.is_empty())
                        .bind(now)
                        .execute(&mut *conn)
                        .await
                        .map_err(StorageError::from)?;

                        for (position, (media_id, alt)) in post.media.iter().enumerate() {
                            let attached = sqlx::query(
                                "UPDATE media SET post_id = ?, position = ?, alt = ? \
                                 WHERE id = ? AND owner_id = ? AND post_id IS NULL",
                            )
                            .bind(id)
                            .bind(i64::try_from(position).unwrap_or(0))
                            .bind(alt.as_str())
                            .bind(media_id)
                            .bind(&author_id)
                            .execute(&mut *conn)
                            .await
                            .map_err(StorageError::from)?;
                            if attached.rows_affected() != 1 {
                                return Err(CreatePostError::MediaNotFound { post: index });
                            }
                        }

                        for username in &post.mentions {
                            sqlx::query(
                                "INSERT OR IGNORE INTO mentions (post_id, user_id) \
                                 SELECT ?, id FROM users WHERE username = ? AND id <> ?",
                            )
                            .bind(id)
                            .bind(username)
                            .bind(&author_id)
                            .execute(&mut *conn)
                            .await
                            .map_err(StorageError::from)?;
                        }

                        outbox::record(
                            conn,
                            "post.created",
                            json!({ "post_id": id, "author_id": author_id, "reply_to_id": parent }),
                        )
                        .await?;

                        root = Some(root_id);
                        parent = Some(id.clone());
                    }
                    Ok(ids)
                })
            })
            .await
    }

    /// Deletes a post. One with replies becomes a tombstone (text and images
    /// removed) so the conversation under it stays readable. Returns the
    /// media file paths to delete from disk.
    pub async fn delete(&self, author_id: &str, id: &str) -> Result<Vec<String>, DeletePostError> {
        let (author_id, id) = (author_id.to_owned(), id.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    let row: Option<(String, Option<i64>)> =
                        sqlx::query_as("SELECT author_id, deleted_at FROM posts WHERE id = ?")
                            .bind(&id)
                            .fetch_optional(&mut *conn)
                            .await
                            .map_err(StorageError::from)?;
                    match row {
                        None | Some((_, Some(_))) => return Err(DeletePostError::NotFound),
                        Some((owner, None)) if owner != author_id => {
                            return Err(DeletePostError::NotAuthor);
                        }
                        Some(_) => {}
                    }

                    let files: Vec<(String, String)> = sqlx::query_as(
                        "DELETE FROM media WHERE post_id = ? RETURNING full_path, feed_path",
                    )
                    .bind(&id)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(StorageError::from)?;
                    sqlx::query("DELETE FROM mentions WHERE post_id = ?")
                        .bind(&id)
                        .execute(&mut *conn)
                        .await
                        .map_err(StorageError::from)?;
                    sqlx::query(
                        "UPDATE posts SET body = '', has_media = 0, deleted_at = ? WHERE id = ?",
                    )
                    .bind(now_ms())
                    .bind(&id)
                    .execute(&mut *conn)
                    .await
                    .map_err(StorageError::from)?;

                    prune_tombstones(conn, id.clone()).await?;
                    outbox::record(
                        conn,
                        "post.deleted",
                        json!({ "post_id": id, "author_id": author_id }),
                    )
                    .await?;

                    Ok(files.into_iter().flat_map(|(a, b)| [a, b]).collect())
                })
            })
            .await
    }

    /// Attaches each post's images (one query for the whole list).
    async fn with_media(
        &self,
        mut posts: Vec<PostRecord>,
    ) -> Result<Vec<PostRecord>, StorageError> {
        if posts.is_empty() {
            return Ok(posts);
        }
        let sql = format!(
            "SELECT {MEDIA_COLUMNS} FROM media WHERE post_id IN ({}) ORDER BY position",
            placeholders(1, posts.len())
        );
        let mut query = sqlx::query_as::<_, MediaRecord>(&sql);
        for post in &posts {
            query = query.bind(&post.id);
        }
        let mut by_post: HashMap<String, Vec<MediaRecord>> = HashMap::new();
        for media in query.fetch_all(self.db.read()).await? {
            if let Some(post_id) = media.post_id.clone() {
                by_post.entry(post_id).or_default().push(media);
            }
        }
        for post in &mut posts {
            post.media = by_post.remove(&post.id).unwrap_or_default();
        }
        Ok(posts)
    }
}

/// Checks the parent can be replied to and returns its conversation root.
async fn check_can_reply(
    conn: &mut SqliteConnection,
    author_id: &str,
    parent_id: &str,
) -> Result<String, CreatePostError> {
    let parent: Option<(String, String)> =
        sqlx::query_as("SELECT root_id, author_id FROM posts WHERE id = ? AND deleted_at IS NULL")
            .bind(parent_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(StorageError::from)?;
    let Some((root_id, parent_author)) = parent else {
        return Err(CreatePostError::ParentNotFound);
    };

    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM blocks \
         WHERE (blocker_id = ?1 AND blocked_id = ?2) OR (blocker_id = ?2 AND blocked_id = ?1))",
    )
    .bind(author_id)
    .bind(&parent_author)
    .fetch_one(&mut *conn)
    .await
    .map_err(StorageError::from)?;
    if blocked {
        return Err(CreatePostError::Blocked);
    }
    Ok(root_id)
}

/// Removes tombstones nothing hangs off any more, starting at `id` and
/// walking up the conversation.
async fn prune_tombstones(conn: &mut SqliteConnection, id: String) -> Result<(), StorageError> {
    let mut next = Some(id);
    while let Some(id) = next.take() {
        let removed: Option<Option<String>> = sqlx::query_scalar(
            "DELETE FROM posts WHERE id = ? AND deleted_at IS NOT NULL \
             AND NOT EXISTS (SELECT 1 FROM posts r WHERE r.reply_to_id = posts.id) \
             RETURNING reply_to_id",
        )
        .bind(&id)
        .fetch_optional(&mut *conn)
        .await?;
        next = removed.flatten();
    }
    Ok(())
}

/// `?start, ?start+1, …` for `count` numbered parameters.
fn placeholders(start: usize, count: usize) -> String {
    (start..start + count)
        .map(|n| format!("?{n}"))
        .collect::<Vec<_>>()
        .join(", ")
}
