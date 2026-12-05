//! Writing domain events to the transactional outbox.
//!
//! Events are inserted in the same transaction as the change that caused
//! them, so an event exists if and only if the change was committed.
//! Background workers (notifications, search indexing) consume them later.

use althing_domain::{ids::EventId, time::now_ms};
use sqlx::SqliteConnection;

use crate::{Db, StorageError};

/// Appends an event. Call only inside a writer transaction.
pub(crate) async fn record(
    conn: &mut SqliteConnection,
    kind: &str,
    payload: serde_json::Value,
) -> Result<(), StorageError> {
    sqlx::query("INSERT INTO outbox_events (id, kind, payload, created_at) VALUES (?, ?, ?, ?)")
        .bind(EventId::new().to_string())
        .bind(kind)
        .bind(payload.to_string())
        .bind(now_ms())
        .execute(conn)
        .await?;
    Ok(())
}

/// How many times a failing event is retried before it's left for a human
/// to look at (`attempts` and `last_error` say what went wrong).
pub const MAX_ATTEMPTS: i64 = 5;

/// An event waiting to be processed.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OutboxEvent {
    pub id: String,
    pub kind: String,
    /// JSON object.
    pub payload: String,
    pub created_at: i64,
    pub attempts: i64,
}

impl OutboxEvent {
    /// A string field of the payload.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<String> {
        serde_json::from_str::<serde_json::Value>(&self.payload)
            .ok()?
            .get(name)?
            .as_str()
            .map(str::to_owned)
    }
}

/// Reading and settling outbox events. Obtain with [`Db::outbox`].
pub struct Outbox<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn outbox(&self) -> Outbox<'_> {
        Outbox { db: self }
    }
}

impl Outbox<'_> {
    /// The oldest unprocessed events that haven't failed too often.
    pub async fn pending(&self, limit: u32) -> Result<Vec<OutboxEvent>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT id, kind, payload, created_at, attempts FROM outbox_events \
             WHERE processed_at IS NULL AND attempts < ?1 ORDER BY created_at, id LIMIT ?2",
        )
        .bind(MAX_ATTEMPTS)
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// Records a failed attempt; the event is retried later.
    pub async fn record_failure(&self, id: &str, error: &str) -> Result<(), StorageError> {
        let (id, error) = (id.to_owned(), error.chars().take(500).collect::<String>());
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query(
                        "UPDATE outbox_events SET attempts = attempts + 1, last_error = ? WHERE id = ?",
                    )
                    .bind(error)
                    .bind(id)
                    .execute(&mut *conn)
                    .await?;
                    Ok(())
                })
            })
            .await
    }

    /// Deletes events processed more than `age_ms` ago. Returns how many.
    pub async fn delete_processed(&self, age_ms: i64) -> Result<u64, StorageError> {
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    Ok(
                        sqlx::query("DELETE FROM outbox_events WHERE processed_at < ?")
                            .bind(now_ms() - age_ms)
                            .execute(&mut *conn)
                            .await?
                            .rows_affected(),
                    )
                })
            })
            .await
    }
}

/// Marks `id` processed. Returns `false` if it already was, which makes the
/// handler that calls this first idempotent: inside one transaction, either
/// the event is claimed and its effects are written, or neither happens.
pub(crate) async fn claim(conn: &mut SqliteConnection, id: &str) -> Result<bool, StorageError> {
    Ok(sqlx::query(
        "UPDATE outbox_events SET processed_at = ? WHERE id = ? AND processed_at IS NULL",
    )
    .bind(now_ms())
    .bind(id)
    .execute(conn)
    .await?
    .rows_affected()
        == 1)
}
