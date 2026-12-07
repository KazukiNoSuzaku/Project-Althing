//! User accounts and profiles.

use althing_domain::{
    ids::UserId,
    time::now_ms,
    user::{Bio, DisplayName, Email, Location, Username, Website},
};

use serde_json::json;

use crate::{Db, StorageError, outbox};

/// A row from `users`.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UserRecord {
    pub id: String,
    pub username: String,
    pub email: String,
    pub password_hash: String,
    pub display_name: String,
    pub bio: String,
    pub location: String,
    pub website: String,
    pub avatar_path: Option<String>,
    pub banner_path: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

pub struct NewUser {
    pub username: Username,
    pub email: Email,
    pub display_name: DisplayName,
    pub password_hash: String,
}

pub struct ProfileUpdate {
    pub display_name: DisplayName,
    pub bio: Bio,
    pub location: Location,
    pub website: Website,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageSlot {
    Avatar,
    Banner,
}

impl ImageSlot {
    fn column(self) -> &'static str {
        match self {
            Self::Avatar => "avatar_path",
            Self::Banner => "banner_path",
        }
    }
}

/// Why a new account couldn't be created.
#[derive(Debug, thiserror::Error)]
pub enum CreateUserError {
    #[error("username is taken")]
    UsernameTaken,
    #[error("email is already registered")]
    EmailTaken,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

const USER_COLUMNS: &str = "id, username, email, password_hash, display_name, bio, location, \
                            website, avatar_path, banner_path, created_at, updated_at";

/// Repository for `users`. Obtain with [`Db::users`].
pub struct Users<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn users(&self) -> Users<'_> {
        Users { db: self }
    }
}

impl Users<'_> {
    pub async fn create(&self, new: NewUser) -> Result<UserRecord, CreateUserError> {
        let now = now_ms();
        let record = UserRecord {
            id: UserId::new().to_string(),
            username: new.username.into_inner(),
            email: new.email.into_inner(),
            password_hash: new.password_hash,
            display_name: new.display_name.into_inner(),
            bio: String::new(),
            location: String::new(),
            website: String::new(),
            avatar_path: None,
            banner_path: None,
            created_at: now,
            updated_at: now,
        };

        let row = record.clone();
        let result = self
            .db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query(
                        "INSERT INTO users (id, username, email, password_hash, display_name, created_at, updated_at) \
                         VALUES (?, ?, ?, ?, ?, ?, ?)",
                    )
                    .bind(&row.id)
                    .bind(&row.username)
                    .bind(&row.email)
                    .bind(&row.password_hash)
                    .bind(&row.display_name)
                    .bind(row.created_at)
                    .bind(row.updated_at)
                    .execute(&mut *conn)
                    .await?;
                    outbox::record(conn, "user.created", json!({ "user_id": row.id })).await?;
                    Ok(())
                })
            })
            .await;

        match result {
            Ok(()) => Ok(record),
            Err(error) => Err(match error.unique_violation() {
                Some("users.username") => CreateUserError::UsernameTaken,
                Some("users.email") => CreateUserError::EmailTaken,
                _ => CreateUserError::Storage(error),
            }),
        }
    }

    pub async fn find_by_id(&self, id: &str) -> Result<Option<UserRecord>, StorageError> {
        let sql = format!("SELECT {USER_COLUMNS} FROM users WHERE id = ?");
        Ok(sqlx::query_as(&sql)
            .bind(id)
            .fetch_optional(self.db.read())
            .await?)
    }

    /// Case-insensitive (the column is `COLLATE NOCASE`).
    pub async fn find_by_username(
        &self,
        username: &str,
    ) -> Result<Option<UserRecord>, StorageError> {
        let sql = format!("SELECT {USER_COLUMNS} FROM users WHERE username = ?");
        Ok(sqlx::query_as(&sql)
            .bind(username.trim_start_matches('@'))
            .fetch_optional(self.db.read())
            .await?)
    }

    /// Login accepts either a username or an email address.
    pub async fn find_by_login(&self, login: &str) -> Result<Option<UserRecord>, StorageError> {
        let login = login.trim();
        if login.contains('@') && !login.starts_with('@') {
            let sql = format!("SELECT {USER_COLUMNS} FROM users WHERE email = ?");
            Ok(sqlx::query_as(&sql)
                .bind(login.to_lowercase())
                .fetch_optional(self.db.read())
                .await?)
        } else {
            self.find_by_username(login).await
        }
    }

    /// People to pick from when starting a conversation: accounts the viewer
    /// follows whose name or username starts with `query`, then anyone whose
    /// username does. With an empty `query`, the accounts the viewer followed
    /// most recently. Never the viewer, and nobody either side blocks.
    pub async fn lookup(
        &self,
        viewer: &str,
        query: &str,
        limit: u32,
    ) -> Result<Vec<UserRecord>, StorageError> {
        let query = query.trim().trim_start_matches('@');
        let columns = USER_COLUMNS
            .split(", ")
            .map(|c| format!("u.{c}"))
            .collect::<Vec<_>>()
            .join(", ");
        let not_blocked = "NOT EXISTS (SELECT 1 FROM blocks b \
             WHERE (b.blocker_id = ?1 AND b.blocked_id = u.id) OR (b.blocker_id = u.id AND b.blocked_id = ?1))";
        // Display names match at the start of any word; LIKE ignores ASCII case.
        let escaped = query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let followed_sql = format!(
            "SELECT {columns} FROM follows f JOIN users u ON u.id = f.followee_id \
             WHERE f.follower_id = ?1 AND {not_blocked} AND (?2 = '' \
                OR u.username LIKE ?3 ESCAPE '\\' OR u.display_name LIKE ?3 ESCAPE '\\' \
                OR u.display_name LIKE ?4 ESCAPE '\\') \
             ORDER BY f.created_at DESC LIMIT ?5"
        );
        let mut found: Vec<UserRecord> = sqlx::query_as(&followed_sql)
            .bind(viewer)
            .bind(query)
            .bind(format!("{escaped}%"))
            .bind(format!("% {escaped}%"))
            .bind(limit)
            .fetch_all(self.db.read())
            .await?;
        if query.is_empty() || found.len() >= limit as usize {
            return Ok(found);
        }
        // A range on the NOCASE username index: everything starting with `query`.
        let prefix_sql = format!(
            "SELECT {columns} FROM users u \
             WHERE u.username >= ?2 AND u.username < ?3 AND u.id <> ?1 AND {not_blocked} \
             ORDER BY u.username LIMIT ?4"
        );
        let more: Vec<UserRecord> = sqlx::query_as(&prefix_sql)
            .bind(viewer)
            .bind(query)
            .bind(format!("{query}\u{10FFFF}"))
            .bind(limit)
            .fetch_all(self.db.read())
            .await?;
        for user in more {
            if found.len() >= limit as usize {
                break;
            }
            if !found.iter().any(|f| f.id == user.id) {
                found.push(user);
            }
        }
        Ok(found)
    }

    pub async fn username_exists(&self, username: &str) -> Result<bool, StorageError> {
        Ok(
            sqlx::query_scalar::<_, i64>("SELECT EXISTS (SELECT 1 FROM users WHERE username = ?)")
                .bind(username)
                .fetch_one(self.db.read())
                .await?
                == 1,
        )
    }

    pub async fn update_profile(
        &self,
        id: &str,
        update: ProfileUpdate,
    ) -> Result<Option<UserRecord>, StorageError> {
        let id = id.to_owned();
        let sql = format!(
            "UPDATE users SET display_name = ?, bio = ?, location = ?, website = ?, updated_at = ? \
             WHERE id = ? RETURNING {USER_COLUMNS}"
        );
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    let user: Option<UserRecord> = sqlx::query_as(&sql)
                        .bind(update.display_name.as_str())
                        .bind(update.bio.as_str())
                        .bind(update.location.as_str())
                        .bind(update.website.as_str())
                        .bind(now_ms())
                        .bind(&id)
                        .fetch_optional(&mut *conn)
                        .await?;
                    if user.is_some() {
                        outbox::record(conn, "user.updated", json!({ "user_id": id })).await?;
                    }
                    Ok(user)
                })
            })
            .await
    }

    /// Sets (or clears, with `None`) the avatar or banner. Returns the updated
    /// user and the previous file path, so the caller can delete the old file.
    pub async fn set_image(
        &self,
        id: &str,
        slot: ImageSlot,
        path: Option<String>,
    ) -> Result<Option<(UserRecord, Option<String>)>, StorageError> {
        let id = id.to_owned();
        let column = slot.column();
        let select_old = format!("SELECT {column} FROM users WHERE id = ?");
        let update = format!(
            "UPDATE users SET {column} = ?, updated_at = ? WHERE id = ? RETURNING {USER_COLUMNS}"
        );

        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    let Some(previous) = sqlx::query_scalar::<_, Option<String>>(&select_old)
                        .bind(&id)
                        .fetch_optional(&mut *conn)
                        .await?
                    else {
                        return Ok(None);
                    };
                    let user: UserRecord = sqlx::query_as(&update)
                        .bind(path)
                        .bind(now_ms())
                        .bind(&id)
                        .fetch_one(&mut *conn)
                        .await?;
                    Ok(Some((user, previous)))
                })
            })
            .await
    }
}
