//! Stories: photos visible for 24 hours, and who has seen them.
//!
//! Expiry is enforced twice: every read filters on `expires_at`, so a story
//! disappears on time even if cleanup is late, and a background job deletes
//! expired rows (and returns their files to delete).

use althing_domain::{story::MAX_ACTIVE_STORIES, time::now_ms};

use crate::{Db, StorageError};

/// A story with its author, as `viewer` sees it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct StoryRecord {
    pub id: String,
    pub author_id: String,
    pub author_username: String,
    pub author_display_name: String,
    pub author_avatar_path: Option<String>,
    pub image_path: String,
    pub width: i64,
    pub height: i64,
    pub blurhash: String,
    pub caption: String,
    pub created_at: i64,
    pub expires_at: i64,
    /// The viewer has seen it.
    pub seen: bool,
    /// How many people have seen it (only counted for the viewer's own).
    pub view_count: i64,
}

pub struct NewStory {
    pub id: String,
    pub author_id: String,
    pub image_path: String,
    pub width: u32,
    pub height: u32,
    pub blurhash: String,
    pub caption: String,
    pub created_at: i64,
    pub expires_at: i64,
}

/// Someone who saw a story.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct StoryViewer {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_path: Option<String>,
    pub viewed_at: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum CreateStoryError {
    #[error("too many stories are up at once")]
    TooMany,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// `?1` viewer, `?2` now.
const STORY_SELECT: &str = "SELECT s.id, s.author_id, u.username AS author_username, \
        u.display_name AS author_display_name, u.avatar_path AS author_avatar_path, \
        s.image_path, s.width, s.height, s.blurhash, s.caption, s.created_at, s.expires_at, \
        EXISTS (SELECT 1 FROM story_views v WHERE v.story_id = s.id AND v.viewer_id = ?1) AS seen, \
        CASE WHEN s.author_id = ?1 \
             THEN (SELECT COUNT(*) FROM story_views v WHERE v.story_id = s.id) ELSE 0 END AS view_count \
    FROM stories s JOIN users u ON u.id = s.author_id \
    WHERE s.expires_at > ?2 \
      AND NOT EXISTS (SELECT 1 FROM blocks b \
          WHERE (b.blocker_id = ?1 AND b.blocked_id = s.author_id) \
             OR (b.blocker_id = s.author_id AND b.blocked_id = ?1))";

/// Repository for `stories`. Obtain with [`Db::stories`].
pub struct Stories<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn stories(&self) -> Stories<'_> {
        Stories { db: self }
    }
}

impl Stories<'_> {
    /// Posts a story, unless the author already has the maximum up.
    pub async fn create(&self, new: NewStory) -> Result<(), CreateStoryError> {
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    let active: i64 = sqlx::query_scalar(
                        "SELECT COUNT(*) FROM stories WHERE author_id = ? AND expires_at > ?",
                    )
                    .bind(&new.author_id)
                    .bind(new.created_at)
                    .fetch_one(&mut *conn)
                    .await
                    .map_err(StorageError::from)?;
                    if active >= MAX_ACTIVE_STORIES {
                        return Err(CreateStoryError::TooMany);
                    }
                    sqlx::query(
                        "INSERT INTO stories (id, author_id, image_path, width, height, blurhash, \
                         caption, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    )
                    .bind(&new.id)
                    .bind(&new.author_id)
                    .bind(&new.image_path)
                    .bind(new.width)
                    .bind(new.height)
                    .bind(&new.blurhash)
                    .bind(&new.caption)
                    .bind(new.created_at)
                    .bind(new.expires_at)
                    .execute(&mut *conn)
                    .await
                    .map_err(StorageError::from)?;
                    Ok(())
                })
            })
            .await
    }

    /// Live stories of the viewer and the accounts they follow, grouped by
    /// author (in author ID order), oldest first within each author.
    pub async fn tray(&self, viewer: &str) -> Result<Vec<StoryRecord>, StorageError> {
        let sql = format!(
            "{STORY_SELECT} AND (s.author_id = ?1 OR s.author_id IN \
                 (SELECT followee_id FROM follows WHERE follower_id = ?1)) \
             ORDER BY s.author_id, s.id"
        );
        Ok(sqlx::query_as(&sql)
            .bind(viewer)
            .bind(now_ms())
            .fetch_all(self.db.read())
            .await?)
    }

    /// One account's live stories, oldest first.
    pub async fn by_author(
        &self,
        viewer: &str,
        author: &str,
    ) -> Result<Vec<StoryRecord>, StorageError> {
        let sql = format!("{STORY_SELECT} AND s.author_id = ?3 ORDER BY s.id");
        Ok(sqlx::query_as(&sql)
            .bind(viewer)
            .bind(now_ms())
            .bind(author)
            .fetch_all(self.db.read())
            .await?)
    }

    /// One live story (`None` if gone, expired or hidden by a block).
    pub async fn get(&self, viewer: &str, id: &str) -> Result<Option<StoryRecord>, StorageError> {
        let sql = format!("{STORY_SELECT} AND s.id = ?3");
        Ok(sqlx::query_as(&sql)
            .bind(viewer)
            .bind(now_ms())
            .bind(id)
            .fetch_optional(self.db.read())
            .await?)
    }

    /// Records that `viewer` saw a story. Returns `false` if it's their own
    /// or they had already seen it.
    pub async fn mark_viewed(&self, viewer: &str, story_id: &str) -> Result<bool, StorageError> {
        let (viewer, story_id) = (viewer.to_owned(), story_id.to_owned());
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    let now = now_ms();
                    Ok(sqlx::query(
                        "INSERT OR IGNORE INTO story_views (story_id, viewer_id, viewed_at) \
                         SELECT id, ?2, ?3 FROM stories \
                         WHERE id = ?1 AND author_id <> ?2 AND expires_at > ?3",
                    )
                    .bind(&story_id)
                    .bind(&viewer)
                    .bind(now)
                    .execute(&mut *conn)
                    .await?
                    .rows_affected()
                        == 1)
                })
            })
            .await
    }

    /// Who saw `author`'s story, most recent first. `None` if the story
    /// isn't theirs (or is gone).
    pub async fn viewers(
        &self,
        author: &str,
        story_id: &str,
    ) -> Result<Option<Vec<StoryViewer>>, StorageError> {
        let owned: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM stories WHERE id = ? AND author_id = ? AND expires_at > ?)",
        )
        .bind(story_id)
        .bind(author)
        .bind(now_ms())
        .fetch_one(self.db.read())
        .await?;
        if !owned {
            return Ok(None);
        }
        Ok(Some(
            sqlx::query_as(
                "SELECT u.id, u.username, u.display_name, u.avatar_path, v.viewed_at \
                 FROM story_views v JOIN users u ON u.id = v.viewer_id \
                 WHERE v.story_id = ? ORDER BY v.viewed_at DESC, u.id LIMIT 500",
            )
            .bind(story_id)
            .fetch_all(self.db.read())
            .await?,
        ))
    }

    /// Deletes the author's story. Returns its image path (`None` if it
    /// wasn't theirs).
    pub async fn delete(&self, author: &str, id: &str) -> Result<Option<String>, StorageError> {
        let (author, id) = (author.to_owned(), id.to_owned());
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    Ok(sqlx::query_scalar(
                        "DELETE FROM stories WHERE id = ? AND author_id = ? RETURNING image_path",
                    )
                    .bind(id)
                    .bind(author)
                    .fetch_optional(&mut *conn)
                    .await?)
                })
            })
            .await
    }

    /// Deletes every story expired at `now` (and, by cascade, its views).
    /// Returns the image paths to delete from disk.
    pub async fn delete_expired(&self, now: i64) -> Result<Vec<String>, StorageError> {
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    Ok(sqlx::query_scalar(
                        "DELETE FROM stories WHERE expires_at <= ? RETURNING image_path",
                    )
                    .bind(now)
                    .fetch_all(&mut *conn)
                    .await?)
                })
            })
            .await
    }
}
