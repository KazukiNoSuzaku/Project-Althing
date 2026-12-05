//! Login sessions. Only SHA-256 hashes of session tokens are stored.

use althing_domain::time::now_ms;

use crate::{Db, StorageError, users::UserRecord};

pub struct NewSession {
    pub token_hash: String,
    pub user_id: String,
    pub expires_at: i64,
    pub user_agent: Option<String>,
}

/// Repository for `sessions`. Obtain with [`Db::sessions`].
pub struct Sessions<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn sessions(&self) -> Sessions<'_> {
        Sessions { db: self }
    }
}

impl Sessions<'_> {
    pub async fn create(&self, session: NewSession) -> Result<(), StorageError> {
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query(
                        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at, user_agent) \
                         VALUES (?, ?, ?, ?, ?)",
                    )
                    .bind(session.token_hash)
                    .bind(session.user_id)
                    .bind(now_ms())
                    .bind(session.expires_at)
                    .bind(session.user_agent)
                    .execute(&mut *conn)
                    .await?;
                    Ok(())
                })
            })
            .await
    }

    /// The user a live (unexpired) session belongs to.
    pub async fn find_user(&self, token_hash: &str) -> Result<Option<UserRecord>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT u.id, u.username, u.email, u.password_hash, u.display_name, u.bio, u.location, \
                    u.website, u.avatar_path, u.banner_path, u.created_at, u.updated_at \
             FROM sessions s JOIN users u ON u.id = s.user_id \
             WHERE s.token_hash = ? AND s.expires_at > ?",
        )
        .bind(token_hash)
        .bind(now_ms())
        .fetch_optional(self.db.read())
        .await?)
    }

    pub async fn delete(&self, token_hash: &str) -> Result<(), StorageError> {
        let token_hash = token_hash.to_owned();
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
                        .bind(token_hash)
                        .execute(&mut *conn)
                        .await?;
                    Ok(())
                })
            })
            .await
    }

    /// Removes expired sessions. Returns how many were deleted.
    pub async fn delete_expired(&self) -> Result<u64, StorageError> {
        self.db
            .writer()
            .transaction(|conn| {
                Box::pin(async move {
                    let result = sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
                        .bind(now_ms())
                        .execute(&mut *conn)
                        .await?;
                    Ok(result.rows_affected())
                })
            })
            .await
    }
}
