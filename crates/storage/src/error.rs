#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("the database writer has shut down")]
    WriterClosed,
}

impl StorageError {
    /// If this is a UNIQUE constraint failure, the constrained column as
    /// `table.column` (e.g. `users.email`).
    #[must_use]
    pub fn unique_violation(&self) -> Option<&str> {
        let Self::Database(sqlx::Error::Database(db_error)) = self else {
            return None;
        };
        if !db_error.is_unique_violation() {
            return None;
        }
        // SQLite: "UNIQUE constraint failed: users.email"
        db_error
            .message()
            .rsplit_once(": ")
            .map(|(_, column)| column)
    }
}
