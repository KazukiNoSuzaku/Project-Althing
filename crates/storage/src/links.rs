//! Link previews: one row per URL, shared by every post that links it.

use althing_domain::{ids::ulid_floor, time::now_ms};

use crate::{Db, StorageError};

/// A fetched preview.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct LinkPreviewRecord {
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub site_name: Option<String>,
    pub image_path: Option<String>,
    pub image_width: Option<i64>,
    pub image_height: Option<i64>,
}

/// What's stored for a URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredPreview {
    Ok(LinkPreviewRecord),
    /// The last fetch failed, at this time.
    Failed {
        fetched_at: i64,
    },
}

#[derive(sqlx::FromRow)]
struct Row {
    status: String,
    fetched_at: i64,
    #[sqlx(flatten)]
    record: LinkPreviewRecord,
}

/// Repository for `link_previews`. Obtain with [`Db::links`].
pub struct Links<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn links(&self) -> Links<'_> {
        Links { db: self }
    }
}

impl Links<'_> {
    pub async fn get(&self, url: &str) -> Result<Option<StoredPreview>, StorageError> {
        let row: Option<Row> = sqlx::query_as(
            "SELECT url, status, title, description, site_name, image_path, image_width, image_height, \
                    fetched_at \
             FROM link_previews WHERE url = ?",
        )
        .bind(url)
        .fetch_optional(self.db.read())
        .await?;
        Ok(row.map(|row| match row.status.as_str() {
            "ok" => StoredPreview::Ok(row.record),
            _ => StoredPreview::Failed {
                fetched_at: row.fetched_at,
            },
        }))
    }

    /// Stores a fetched preview (replacing what was there). Returns the
    /// image file it replaced, to delete.
    pub async fn save(&self, record: LinkPreviewRecord) -> Result<Option<String>, StorageError> {
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    let old: Option<Option<String>> =
                        sqlx::query_scalar("SELECT image_path FROM link_previews WHERE url = ?")
                            .bind(&record.url)
                            .fetch_optional(&mut *conn)
                            .await?;
                    sqlx::query(
                        "INSERT OR REPLACE INTO link_previews \
                         (url, status, title, description, site_name, image_path, image_width, image_height, fetched_at) \
                         VALUES (?, 'ok', ?, ?, ?, ?, ?, ?, ?)",
                    )
                    .bind(&record.url)
                    .bind(&record.title)
                    .bind(&record.description)
                    .bind(&record.site_name)
                    .bind(&record.image_path)
                    .bind(record.image_width)
                    .bind(record.image_height)
                    .bind(now_ms())
                    .execute(&mut *conn)
                    .await?;
                    Ok(old.flatten().filter(|path| record.image_path.as_ref() != Some(path)))
                })
            })
            .await
    }

    /// Remembers that `url` couldn't be previewed (a stored preview is kept).
    pub async fn save_failed(&self, url: &str) -> Result<(), StorageError> {
        let url = url.to_owned();
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query(
                        "INSERT INTO link_previews (url, status, fetched_at) VALUES (?, 'failed', ?) \
                         ON CONFLICT (url) DO UPDATE SET fetched_at = excluded.fetched_at \
                         WHERE status = 'failed'",
                    )
                    .bind(&url)
                    .bind(now_ms())
                    .execute(&mut *conn)
                    .await?;
                    Ok(())
                })
            })
            .await
    }

    /// Links in posts from the last `window_ms` that need fetching, newest
    /// first: never fetched, or failed before the post was published (a
    /// composer's fetch that timed out shouldn't cost the post its card),
    /// or failed more than `retry_failed_ms` ago.
    pub async fn pending(
        &self,
        window_ms: i64,
        retry_failed_ms: i64,
        limit: u32,
    ) -> Result<Vec<String>, StorageError> {
        let now = now_ms();
        Ok(sqlx::query_scalar(
            "SELECT p.link_url FROM posts p \
             LEFT JOIN link_previews lp ON lp.url = p.link_url \
             WHERE p.link_url IS NOT NULL AND p.id > ? AND p.deleted_at IS NULL \
               AND (lp.url IS NULL \
                    OR (lp.status = 'failed' AND (lp.fetched_at < p.created_at OR lp.fetched_at < ?))) \
             GROUP BY p.link_url ORDER BY MAX(p.id) DESC LIMIT ?",
        )
        .bind(ulid_floor(now - window_ms))
        .bind(now - retry_failed_ms)
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }
}
