//! Uploaded images, before and after they're attached to a post.

use althing_domain::time::now_ms;

use crate::{Db, StorageError};

/// A row from `media`.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MediaRecord {
    pub id: String,
    pub owner_id: String,
    pub post_id: Option<String>,
    pub position: i64,
    pub full_path: String,
    pub feed_path: String,
    pub width: i64,
    pub height: i64,
    pub blurhash: String,
    pub alt: String,
    pub created_at: i64,
}

pub struct NewMedia {
    pub id: String,
    pub owner_id: String,
    pub full_path: String,
    pub feed_path: String,
    pub width: u32,
    pub height: u32,
    pub blurhash: String,
}

pub(crate) const MEDIA_COLUMNS: &str = "id, owner_id, post_id, position, full_path, feed_path, \
                                        width, height, blurhash, alt, created_at";

/// Repository for `media`. Obtain with [`Db::media`].
pub struct Media<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn media(&self) -> Media<'_> {
        Media { db: self }
    }
}

impl Media<'_> {
    /// Records an uploaded image that isn't attached to a post yet.
    pub async fn create(&self, new: NewMedia) -> Result<MediaRecord, StorageError> {
        let sql = format!(
            "INSERT INTO media (id, owner_id, full_path, feed_path, width, height, blurhash, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING {MEDIA_COLUMNS}"
        );
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    Ok(sqlx::query_as(&sql)
                        .bind(&new.id)
                        .bind(&new.owner_id)
                        .bind(&new.full_path)
                        .bind(&new.feed_path)
                        .bind(new.width)
                        .bind(new.height)
                        .bind(&new.blurhash)
                        .bind(now_ms())
                        .fetch_one(&mut *conn)
                        .await?)
                })
            })
            .await
    }

    /// Deletes images uploaded more than `older_than_ms` ago that were never
    /// attached to a post. Returns their file paths so the caller can delete
    /// the files.
    pub async fn delete_unattached(&self, older_than_ms: i64) -> Result<Vec<String>, StorageError> {
        let cutoff = now_ms() - older_than_ms;
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    let rows: Vec<(String, String)> = sqlx::query_as(
                        "DELETE FROM media WHERE post_id IS NULL AND created_at < ? \
                         RETURNING full_path, feed_path",
                    )
                    .bind(cutoff)
                    .fetch_all(&mut *conn)
                    .await?;
                    Ok(rows.into_iter().flat_map(|(a, b)| [a, b]).collect())
                })
            })
            .await
    }
}
