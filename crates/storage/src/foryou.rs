//! Candidate sources for the For You feed.
//!
//! Each source is a cheap, bounded index scan that proposes post IDs; the
//! `althing-ranking` crate scores and orders them. Time windows use
//! [`ulid_floor`] so "posts from the last two days" is a range scan over an
//! ID-ordered index rather than a filter over everything.

use std::collections::HashMap;

use althing_domain::{ids::ulid_floor, time::now_ms};

use crate::{Db, StorageError, posts::placeholders};

/// What ranking needs to know about a candidate post.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CandidateRow {
    pub id: String,
    pub author_id: String,
    pub created_at: i64,
    pub like_count: i64,
    pub repost_count: i64,
    pub reply_count: i64,
    pub has_media: bool,
}

/// A post liked by accounts the viewer follows.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SocialProof {
    pub post_id: String,
    /// How many of the viewer's follows liked it.
    pub likers: i64,
    /// One of them, to name ("Liked by …").
    pub liker_id: String,
}

/// Repository for For You candidates. Obtain with [`Db::for_you`].
pub struct ForYou<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn for_you(&self) -> ForYou<'_> {
        ForYou { db: self }
    }
}

fn floor_ago(window_ms: i64) -> String {
    ulid_floor(now_ms() - window_ms)
}

impl ForYou<'_> {
    /// Recent top-level posts from accounts `viewer` follows, newest first:
    /// for each followed account, an index seek on `idx_posts_author`.
    pub async fn from_following(
        &self,
        viewer: &str,
        window_ms: i64,
        limit: u32,
    ) -> Result<Vec<String>, StorageError> {
        Ok(sqlx::query_scalar(
            "SELECT p.id FROM follows f \
             JOIN posts p ON p.author_id = f.followee_id AND p.id > ?2 \
             WHERE f.follower_id = ?1 AND p.reply_to_id IS NULL AND p.deleted_at IS NULL \
             ORDER BY p.id DESC LIMIT ?3",
        )
        .bind(viewer)
        .bind(floor_ago(window_ms))
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// Posts that accounts `viewer` follows liked recently, most liked
    /// first (through `idx_likes_user`, newest likes of each follow).
    pub async fn liked_by_following(
        &self,
        viewer: &str,
        window_ms: i64,
        limit: u32,
    ) -> Result<Vec<SocialProof>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT l.post_id, COUNT(*) AS likers, MAX(l.user_id) AS liker_id \
             FROM follows f JOIN likes l ON l.user_id = f.followee_id AND l.id > ?2 \
             WHERE f.follower_id = ?1 \
             GROUP BY l.post_id ORDER BY likers DESC, l.post_id DESC LIMIT ?3",
        )
        .bind(viewer)
        .bind(floor_ago(window_ms))
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// The most engaged-with top-level posts of the window (the same for
    /// everyone: callers cache it).
    pub async fn popular(&self, window_ms: i64, limit: u32) -> Result<Vec<String>, StorageError> {
        Ok(sqlx::query_scalar(
            "SELECT id FROM posts \
             WHERE id > ?1 AND reply_to_id IS NULL AND deleted_at IS NULL \
             ORDER BY like_count + 2 * repost_count + reply_count DESC, id DESC LIMIT ?2",
        )
        .bind(floor_ago(window_ms))
        .bind(limit)
        .fetch_all(self.db.read())
        .await?)
    }

    /// Recent posts carrying any of `tags`, up to `per_tag` each (newest
    /// first, from the hashtag timelines).
    pub async fn tagged(
        &self,
        tags: &[String],
        window_ms: i64,
        per_tag: u32,
    ) -> Result<Vec<String>, StorageError> {
        let floor = floor_ago(window_ms);
        let mut ids = Vec::new();
        for tag in tags {
            let found: Vec<String> = sqlx::query_scalar(
                "SELECT post_id FROM post_hashtags WHERE tag = ? AND post_id > ? \
                 ORDER BY post_id DESC LIMIT ?",
            )
            .bind(tag)
            .bind(&floor)
            .bind(per_tag)
            .fetch_all(self.db.read())
            .await?;
            ids.extend(found);
        }
        Ok(ids)
    }

    /// Ranking features of `ids`, leaving out what `viewer` shouldn't be
    /// recommended: their own posts, replies, deleted posts, posts they
    /// already liked, and anything a block hides.
    pub async fn candidates(
        &self,
        viewer: &str,
        ids: &[String],
    ) -> Result<Vec<CandidateRow>, StorageError> {
        let mut rows = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(500) {
            let sql = format!(
                "SELECT p.id, p.author_id, p.created_at, p.like_count, p.repost_count, p.reply_count, \
                        p.has_media \
                 FROM posts p WHERE p.id IN ({}) \
                   AND p.author_id <> ?1 AND p.reply_to_id IS NULL AND p.deleted_at IS NULL \
                   AND NOT EXISTS (SELECT 1 FROM likes l WHERE l.user_id = ?1 AND l.post_id = p.id) \
                   AND NOT EXISTS (SELECT 1 FROM mutes m WHERE m.muter_id = ?1 AND m.muted_id = p.author_id) \
                   AND NOT EXISTS (SELECT 1 FROM blocks b \
                       WHERE (b.blocker_id = ?1 AND b.blocked_id = p.author_id) \
                          OR (b.blocker_id = p.author_id AND b.blocked_id = ?1))",
                placeholders(2, chunk.len())
            );
            let mut query = sqlx::query_as::<_, CandidateRow>(&sql).bind(viewer);
            for id in chunk {
                query = query.bind(id);
            }
            rows.extend(query.fetch_all(self.db.read()).await?);
        }
        Ok(rows)
    }

    /// The hashtags of `ids`.
    pub async fn hashtags(
        &self,
        ids: &[String],
    ) -> Result<HashMap<String, Vec<String>>, StorageError> {
        let mut tags: HashMap<String, Vec<String>> = HashMap::new();
        for chunk in ids.chunks(500) {
            let sql = format!(
                "SELECT post_id, tag FROM post_hashtags INDEXED BY idx_post_hashtags_post \
                 WHERE post_id IN ({})",
                placeholders(1, chunk.len())
            );
            let mut query = sqlx::query_as::<_, (String, String)>(&sql);
            for id in chunk {
                query = query.bind(id);
            }
            for (post, tag) in query.fetch_all(self.db.read()).await? {
                tags.entry(post).or_default().push(tag);
            }
        }
        Ok(tags)
    }

    /// The accounts `viewer` follows.
    pub async fn following(&self, viewer: &str) -> Result<Vec<String>, StorageError> {
        Ok(
            sqlx::query_scalar("SELECT followee_id FROM follows WHERE follower_id = ?")
                .bind(viewer)
                .fetch_all(self.db.read())
                .await?,
        )
    }
}
