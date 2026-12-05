//! Writing domain events to the transactional outbox.
//!
//! Events are inserted in the same transaction as the change that caused
//! them, so an event exists if and only if the change was committed.
//! Background workers (notifications, search indexing) consume them later.

use althing_domain::{ids::EventId, time::now_ms};
use sqlx::SqliteConnection;

use crate::StorageError;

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
