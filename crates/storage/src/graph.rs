//! Follows and blocks.

use althing_domain::time::now_ms;
use serde_json::json;

use crate::{Db, StorageError, outbox, users::UserRecord};

/// How the viewer and another account relate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, sqlx::FromRow)]
pub struct Relationship {
    /// The viewer follows them.
    pub following: bool,
    /// They follow the viewer.
    pub followed_by: bool,
    /// The viewer blocks them.
    pub blocking: bool,
    /// They block the viewer.
    pub blocked_by: bool,
    /// The viewer mutes them (only the viewer can know).
    pub muting: bool,
}

#[derive(Debug, Clone, Copy, Default, sqlx::FromRow)]
pub struct FollowCounts {
    pub followers: i64,
    pub following: i64,
}

/// An account in a followers/following list, with the viewer's relationship.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ListedUser {
    #[sqlx(flatten)]
    pub user: UserRecord,
    /// When the follow being listed happened (also the page cursor).
    pub listed_at: i64,
    #[sqlx(flatten)]
    pub relationship: Relationship,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowList {
    Followers,
    Following,
}

#[derive(Debug, thiserror::Error)]
pub enum FollowError {
    #[error("one of the two accounts blocks the other")]
    Blocked,
    #[error("you can't follow yourself")]
    SelfFollow,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Repository for `follows` and `blocks`. Obtain with [`Db::graph`].
pub struct Graph<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn graph(&self) -> Graph<'_> {
        Graph { db: self }
    }
}

/// `?1` viewer, and the listed user's id as `u.id`.
const RELATIONSHIP_COLUMNS: &str = "\
    EXISTS (SELECT 1 FROM follows WHERE follower_id = ?1 AND followee_id = u.id) AS following, \
    EXISTS (SELECT 1 FROM follows WHERE follower_id = u.id AND followee_id = ?1) AS followed_by, \
    EXISTS (SELECT 1 FROM blocks WHERE blocker_id = ?1 AND blocked_id = u.id) AS blocking, \
    EXISTS (SELECT 1 FROM blocks WHERE blocker_id = u.id AND blocked_id = ?1) AS blocked_by, \
    EXISTS (SELECT 1 FROM mutes WHERE muter_id = ?1 AND muted_id = u.id) AS muting";

impl Graph<'_> {
    pub async fn relationship(
        &self,
        viewer: &str,
        other: &str,
    ) -> Result<Relationship, StorageError> {
        let sql = format!("SELECT {RELATIONSHIP_COLUMNS} FROM users u WHERE u.id = ?2");
        Ok(sqlx::query_as(&sql)
            .bind(viewer)
            .bind(other)
            .fetch_optional(self.db.read())
            .await?
            .unwrap_or_default())
    }

    pub async fn counts(&self, user_id: &str) -> Result<FollowCounts, StorageError> {
        Ok(sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM follows WHERE followee_id = ?1) AS followers, \
                    (SELECT COUNT(*) FROM follows WHERE follower_id = ?1) AS following",
        )
        .bind(user_id)
        .fetch_one(self.db.read())
        .await?)
    }

    /// Follows `followee`. Returns `false` if already following.
    pub async fn follow(&self, follower: &str, followee: &str) -> Result<bool, FollowError> {
        if follower == followee {
            return Err(FollowError::SelfFollow);
        }
        let (follower, followee) = (follower.to_owned(), followee.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    let blocked: bool = sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM blocks \
                         WHERE (blocker_id = ?1 AND blocked_id = ?2) OR (blocker_id = ?2 AND blocked_id = ?1))",
                    )
                    .bind(&follower)
                    .bind(&followee)
                    .fetch_one(&mut *conn)
                    .await
                    .map_err(StorageError::from)?;
                    if blocked {
                        return Err(FollowError::Blocked);
                    }

                    let inserted = sqlx::query(
                        "INSERT OR IGNORE INTO follows (follower_id, followee_id, created_at) VALUES (?, ?, ?)",
                    )
                    .bind(&follower)
                    .bind(&followee)
                    .bind(now_ms())
                    .execute(&mut *conn)
                    .await
                    .map_err(StorageError::from)?
                    .rows_affected()
                        == 1;
                    if inserted {
                        outbox::record(
                            conn,
                            "follow.created",
                            json!({ "follower_id": follower, "followee_id": followee }),
                        )
                        .await?;
                    }
                    Ok(inserted)
                })
            })
            .await
    }

    pub async fn unfollow(&self, follower: &str, followee: &str) -> Result<(), StorageError> {
        let (follower, followee) = (follower.to_owned(), followee.to_owned());
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    let removed = sqlx::query(
                        "DELETE FROM follows WHERE follower_id = ? AND followee_id = ?",
                    )
                    .bind(&follower)
                    .bind(&followee)
                    .execute(&mut *conn)
                    .await?
                    .rows_affected()
                        == 1;
                    if removed {
                        outbox::record(
                            conn,
                            "follow.deleted",
                            json!({ "follower_id": follower, "followee_id": followee }),
                        )
                        .await?;
                    }
                    Ok(())
                })
            })
            .await
    }

    /// Blocks `blocked` and removes follows in both directions.
    pub async fn block(&self, blocker: &str, blocked: &str) -> Result<(), StorageError> {
        let (blocker, blocked) = (blocker.to_owned(), blocked.to_owned());
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query(
                        "INSERT OR IGNORE INTO blocks (blocker_id, blocked_id, created_at) VALUES (?, ?, ?)",
                    )
                    .bind(&blocker)
                    .bind(&blocked)
                    .bind(now_ms())
                    .execute(&mut *conn)
                    .await?;
                    sqlx::query(
                        "DELETE FROM follows WHERE (follower_id = ?1 AND followee_id = ?2) \
                         OR (follower_id = ?2 AND followee_id = ?1)",
                    )
                    .bind(&blocker)
                    .bind(&blocked)
                    .execute(&mut *conn)
                    .await?;
                    Ok(())
                })
            })
            .await
    }

    /// Mutes `muted` for `muter`. Unlike a block, nothing changes for them:
    /// follows stay, and they can still see and reply to `muter`.
    pub async fn mute(&self, muter: &str, muted: &str) -> Result<(), StorageError> {
        let (muter, muted) = (muter.to_owned(), muted.to_owned());
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query(
                        "INSERT OR IGNORE INTO mutes (muter_id, muted_id, created_at) VALUES (?, ?, ?)",
                    )
                    .bind(&muter)
                    .bind(&muted)
                    .bind(now_ms())
                    .execute(&mut *conn)
                    .await?;
                    Ok(())
                })
            })
            .await
    }

    pub async fn unmute(&self, muter: &str, muted: &str) -> Result<(), StorageError> {
        let (muter, muted) = (muter.to_owned(), muted.to_owned());
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query("DELETE FROM mutes WHERE muter_id = ? AND muted_id = ?")
                        .bind(&muter)
                        .bind(&muted)
                        .execute(&mut *conn)
                        .await?;
                    Ok(())
                })
            })
            .await
    }

    /// Accounts `viewer` mutes, most recently muted first. `before` is the
    /// previous page's last `(listed_at, user id)`.
    pub async fn muted(
        &self,
        viewer: &str,
        before: Option<(i64, String)>,
        limit: u32,
    ) -> Result<Vec<ListedUser>, StorageError> {
        let sql = format!(
            "SELECT u.id, u.username, u.email, u.password_hash, u.display_name, u.bio, u.location, \
                    u.website, u.avatar_path, u.banner_path, u.created_at, u.updated_at, \
                    m.created_at AS listed_at, {RELATIONSHIP_COLUMNS} \
             FROM mutes m JOIN users u ON u.id = m.muted_id \
             WHERE m.muter_id = ?1 AND (m.created_at, u.id) < (?2, ?3) \
             ORDER BY m.created_at DESC, u.id DESC LIMIT ?4"
        );
        let (cursor_time, cursor_id) = before.unwrap_or((i64::MAX, "~".to_owned()));
        Ok(sqlx::query_as(&sql)
            .bind(viewer)
            .bind(cursor_time)
            .bind(cursor_id)
            .bind(limit)
            .fetch_all(self.db.read())
            .await?)
    }

    pub async fn unblock(&self, blocker: &str, blocked: &str) -> Result<(), StorageError> {
        let (blocker, blocked) = (blocker.to_owned(), blocked.to_owned());
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query("DELETE FROM blocks WHERE blocker_id = ? AND blocked_id = ?")
                        .bind(&blocker)
                        .bind(&blocked)
                        .execute(&mut *conn)
                        .await?;
                    Ok(())
                })
            })
            .await
    }

    /// A page of `user_id`'s followers or followed accounts, most recent
    /// first. `before` is the previous page's last `(listed_at, user id)`.
    pub async fn list(
        &self,
        viewer: &str,
        user_id: &str,
        list: FollowList,
        before: Option<(i64, String)>,
        limit: u32,
    ) -> Result<Vec<ListedUser>, StorageError> {
        // Followers: rows where they follow `user_id`; following: the reverse.
        let (listed, anchor) = match list {
            FollowList::Followers => ("follower_id", "followee_id"),
            FollowList::Following => ("followee_id", "follower_id"),
        };
        let sql = format!(
            "SELECT u.id, u.username, u.email, u.password_hash, u.display_name, u.bio, u.location, \
                    u.website, u.avatar_path, u.banner_path, u.created_at, u.updated_at, \
                    f.created_at AS listed_at, {RELATIONSHIP_COLUMNS} \
             FROM follows f JOIN users u ON u.id = f.{listed} \
             WHERE f.{anchor} = ?2 AND (f.created_at, u.id) < (?3, ?4) \
               AND NOT EXISTS (SELECT 1 FROM blocks b WHERE \
                   (b.blocker_id = ?1 AND b.blocked_id = u.id) OR (b.blocker_id = u.id AND b.blocked_id = ?1)) \
             ORDER BY f.created_at DESC, u.id DESC LIMIT ?5"
        );
        let (cursor_time, cursor_id) = before.unwrap_or((i64::MAX, "~".to_owned()));
        Ok(sqlx::query_as(&sql)
            .bind(viewer)
            .bind(user_id)
            .bind(cursor_time)
            .bind(cursor_id)
            .bind(limit)
            .fetch_all(self.db.read())
            .await?)
    }

    /// Accounts by ID with the viewer's relationship, in the order given,
    /// leaving out missing ones and any with a block either way.
    /// (`listed_at` is 0.)
    pub async fn listed(
        &self,
        viewer: &str,
        ids: &[String],
    ) -> Result<Vec<ListedUser>, StorageError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT u.id, u.username, u.email, u.password_hash, u.display_name, u.bio, u.location, \
                    u.website, u.avatar_path, u.banner_path, u.created_at, u.updated_at, \
                    0 AS listed_at, {RELATIONSHIP_COLUMNS} \
             FROM users u WHERE u.id IN ({}) \
               AND NOT EXISTS (SELECT 1 FROM blocks b WHERE \
                   (b.blocker_id = ?1 AND b.blocked_id = u.id) OR (b.blocker_id = u.id AND b.blocked_id = ?1))",
            crate::posts::placeholders(2, ids.len())
        );
        let mut query = sqlx::query_as::<_, ListedUser>(&sql).bind(viewer);
        for id in ids {
            query = query.bind(id);
        }
        let mut by_id: std::collections::HashMap<String, ListedUser> = query
            .fetch_all(self.db.read())
            .await?
            .into_iter()
            .map(|listed| (listed.user.id.clone(), listed))
            .collect();
        Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
    }

    /// Which of `candidates` follow `followee`. Used to reach only the
    /// followers who are online, however many followers there are.
    pub async fn followers_among(
        &self,
        followee: &str,
        candidates: &[String],
    ) -> Result<Vec<String>, StorageError> {
        let mut found = Vec::new();
        // SQLite allows 32,766 parameters; stay well below.
        for chunk in candidates.chunks(500) {
            let sql = format!(
                "SELECT follower_id FROM follows WHERE followee_id = ?1 AND follower_id IN ({}) \
                 AND NOT EXISTS (SELECT 1 FROM mutes m WHERE m.muter_id = follower_id AND m.muted_id = ?1)",
                crate::posts::placeholders(2, chunk.len())
            );
            let mut query = sqlx::query_scalar::<_, String>(&sql).bind(followee);
            for id in chunk {
                query = query.bind(id);
            }
            found.extend(query.fetch_all(self.db.read()).await?);
        }
        Ok(found)
    }
}
