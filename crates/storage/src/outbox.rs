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
    /// Position in the log: grows with every event, in commit order.
    pub seq: i64,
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
            "SELECT seq, id, kind, payload, created_at, attempts FROM outbox_events \
             WHERE processed_at IS NULL AND attempts < ?1 ORDER BY seq LIMIT ?2",
        )
        .bind(MAX_ATTEMPTS)
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// Events after log position `after`, oldest first, whether processed or
    /// not: for consumers that follow the whole log (the search indexer).
    pub async fn since(&self, after: i64, limit: u32) -> Result<Vec<OutboxEvent>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT seq, id, kind, payload, created_at, attempts FROM outbox_events \
             WHERE seq > ? ORDER BY seq LIMIT ?",
        )
        .bind(after)
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// The newest log position (0 if no event was ever written).
    pub async fn last_seq(&self) -> Result<i64, StorageError> {
        Ok(sqlx::query_scalar(
            "SELECT MAX(COALESCE((SELECT MAX(seq) FROM outbox_events), 0), \
                        COALESCE((SELECT seq FROM sqlite_sequence WHERE name = 'outbox_events'), 0))",
        )
        .fetch_one(self.db.read())
        .await?)
    }

    /// Records that `consumer` has applied every event up to `seq`. Events
    /// after the slowest consumer's position are never deleted.
    pub async fn save_cursor(&self, consumer: &str, seq: i64) -> Result<(), StorageError> {
        let consumer = consumer.to_owned();
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query(
                        "INSERT INTO outbox_cursors (consumer, seq) VALUES (?, ?) \
                         ON CONFLICT (consumer) DO UPDATE SET seq = excluded.seq",
                    )
                    .bind(consumer)
                    .bind(seq)
                    .execute(&mut *conn)
                    .await?;
                    Ok(())
                })
            })
            .await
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

    /// Deletes events processed more than `age_ms` ago that every log
    /// consumer has also seen. Returns how many.
    pub async fn delete_processed(&self, age_ms: i64) -> Result<u64, StorageError> {
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    Ok(sqlx::query(
                        "DELETE FROM outbox_events WHERE processed_at < ? \
                             AND seq <= COALESCE((SELECT MIN(seq) FROM outbox_cursors), seq)",
                    )
                    .bind(now_ms() - age_ms)
                    .execute(&mut *conn)
                    .await?
                    .rows_affected())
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
