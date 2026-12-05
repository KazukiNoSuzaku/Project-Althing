use std::time::Duration;

use althing_domain::ids::EventId;
use althing_storage::{Db, DbConfig, StorageError};

async fn open_temp_db() -> (tempfile::TempDir, Db, althing_storage::WriterTask) {
    let dir = tempfile::tempdir().expect("temp dir");
    let (db, task) = Db::open(&DbConfig {
        path: dir.path().join("test.db"),
        read_pool_size: 4,
    })
    .await
    .expect("open db");
    (dir, db, task)
}

async fn insert_event(db: &Db, kind: &'static str) -> Result<EventId, StorageError> {
    let id = EventId::new();
    let id_text = id.to_string();
    db.writer()
        .transaction(move |conn| {
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO outbox_events (id, kind, payload, created_at) VALUES (?, ?, '{}', 0)",
                )
                .bind(id_text)
                .bind(kind)
                .execute(&mut *conn)
                .await?;
                Ok(id)
            })
        })
        .await
}

async fn count_events(db: &Db) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM outbox_events")
        .fetch_one(db.read())
        .await
        .expect("count")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_writes_are_serialized_without_busy_errors() {
    let (_dir, db, task) = open_temp_db().await;

    let handles: Vec<_> = (0..200)
        .map(|_| {
            let db = db.clone();
            tokio::spawn(async move { insert_event(&db, "test.concurrent").await })
        })
        .collect();

    for handle in handles {
        handle.await.expect("task").expect("insert succeeds");
    }

    assert_eq!(count_events(&db).await, 200);

    drop(db);
    task.shutdown(Duration::from_secs(5)).await;
}

#[tokio::test]
async fn failed_transaction_rolls_back() {
    let (_dir, db, task) = open_temp_db().await;

    let result: Result<(), StorageError> = db
        .writer()
        .transaction(|conn| {
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO outbox_events (id, kind, payload, created_at) VALUES ('x', 'k', '{}', 0)",
                )
                .execute(&mut *conn)
                .await?;
                // Second statement violates the JSON check constraint → whole tx rolls back.
                sqlx::query(
                    "INSERT INTO outbox_events (id, kind, payload, created_at) VALUES ('y', 'k', 'not json', 0)",
                )
                .execute(&mut *conn)
                .await?;
                Ok(())
            })
        })
        .await;

    assert!(result.is_err());
    assert_eq!(count_events(&db).await, 0);

    drop(db);
    task.shutdown(Duration::from_secs(5)).await;
}
