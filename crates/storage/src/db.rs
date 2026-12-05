use std::{path::PathBuf, time::Duration};

use sqlx::{
    ConnectOptions,
    migrate::Migrator,
    sqlite::{
        SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteSynchronous,
    },
};

use crate::{StorageError, Writer, WriterTask};

static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// Maximum number of write transactions waiting for the writer before callers
/// start waiting to enqueue (back-pressure).
const WRITE_QUEUE_CAPACITY: usize = 1024;

#[derive(Debug, Clone)]
pub struct DbConfig {
    /// Path to the SQLite database file. Parent directories are created.
    pub path: PathBuf,
    /// Number of read-only connections in the pool.
    pub read_pool_size: u32,
}

/// Handle to the database: a read pool plus the single-writer actor.
/// Cheap to clone.
#[derive(Clone)]
pub struct Db {
    read: SqlitePool,
    writer: Writer,
}

impl Db {
    /// Opens (or creates) the database, runs migrations, and starts the
    /// writer actor.
    pub async fn open(config: &DbConfig) -> Result<(Self, WriterTask), StorageError> {
        if let Some(parent) = config.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let common = SqliteConnectOptions::new()
            .filename(&config.path)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));

        // The write connection creates the file, switches it to WAL mode and
        // applies migrations before any reader connects.
        let mut write_conn = common
            .clone()
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .connect()
            .await?;
        MIGRATOR.run(&mut write_conn).await?;

        let read = SqlitePoolOptions::new()
            .max_connections(config.read_pool_size.max(1))
            .connect_with(common.read_only(true))
            .await?;

        let (writer, task) = Writer::spawn(write_conn, WRITE_QUEUE_CAPACITY);
        tracing::info!(path = %config.path.display(), "database ready");

        Ok((Self { read, writer }, task))
    }

    /// The read-only connection pool. Use for every query that doesn't write.
    #[must_use]
    pub fn read(&self) -> &SqlitePool {
        &self.read
    }

    /// The writer actor. Use for every write.
    #[must_use]
    pub fn writer(&self) -> &Writer {
        &self.writer
    }

    /// Cheap liveness check used by the health endpoint.
    pub async fn ping(&self) -> Result<(), StorageError> {
        sqlx::query_scalar::<_, i64>("SELECT 1")
            .fetch_one(&self.read)
            .await?;
        Ok(())
    }
}
