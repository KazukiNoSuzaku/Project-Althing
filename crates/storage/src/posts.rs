//! Posts, replies and threads.

use std::collections::HashMap;

use althing_domain::{
    ids::PostId,
    post::{AltText, PostBody},
    safety::ReplyPolicy,
    time::now_ms,
};
use serde_json::json;
use sqlx::SqliteConnection;

use crate::{
    Db, StorageError, discovery,
    media::{MEDIA_COLUMNS, MediaRecord},
    outbox,
    safety::ContentFilter,
};

/// A post joined with what's needed to show it: author, the username it
/// replies to, stored counters, the viewer's engagement, images and quote.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PostRecord {
    pub id: String,
    pub author_id: String,
    pub body: String,
    pub reply_to_id: Option<String>,
    pub root_id: String,
    pub created_at: i64,
    /// Set on tombstones: deleted posts kept because they have replies.
    pub deleted_at: Option<i64>,
    pub author_username: String,
    pub author_display_name: String,
    pub author_avatar_path: Option<String>,
    pub reply_to_username: Option<String>,
    pub quote_of_id: Option<String>,
    pub reply_count: i64,
    pub like_count: i64,
    pub repost_count: i64,
    pub quote_count: i64,
    /// The viewer's own engagement (all `false` when logged out).
    pub liked: bool,
    pub reposted: bool,
    pub bookmarked: bool,
    /// Who can reply to the conversation this post is in.
    pub reply_policy: String,
    /// Whether the viewer may reply (the policy, applied to them).
    pub can_reply: bool,
    /// The post's first link, and its preview once fetched.
    pub link_url: Option<String>,
    pub link_title: Option<String>,
    pub link_description: Option<String>,
    pub link_site_name: Option<String>,
    pub link_image_path: Option<String>,
    pub link_image_width: Option<i64>,
    pub link_image_height: Option<i64>,
    #[sqlx(skip)]
    pub media: Vec<MediaRecord>,
    /// The quoted post, if it exists and the viewer can see it. Quotes are
    /// loaded one level deep (a quote inside a quote shows as a link).
    #[sqlx(skip)]
    pub quote: Option<Box<PostRecord>>,
}

/// An entry of a timeline: a post, possibly shown because someone reposted it.
#[derive(Debug, Clone)]
pub struct FeedEntry {
    pub post: PostRecord,
    pub reposted_by: Option<Reposter>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Reposter {
    pub id: String,
    pub username: String,
    pub display_name: String,
}

/// One page of a timeline. `next_cursor` is `None` at the end.
#[derive(Debug, Clone)]
pub struct TimelinePage {
    pub entries: Vec<FeedEntry>,
    pub next_cursor: Option<String>,
}

/// What a timeline query selects before posts are loaded: which post, its
/// position in the list, and who reposted it (for repost entries).
#[derive(Debug, sqlx::FromRow)]
struct FeedKey {
    post_id: String,
    sort_key: String,
    reposter_id: Option<String>,
}

/// One post of a thread being written.
pub struct NewPost {
    pub body: PostBody,
    /// Uploaded media IDs (owned by the author, not yet attached) and their
    /// descriptions, in display order.
    pub media: Vec<(String, AltText)>,
    /// Lowercase usernames mentioned in the body.
    pub mentions: Vec<String>,
    /// Lowercase hashtags (without '#') in the body.
    pub hashtags: Vec<String>,
    /// The first link in the body (previewed in the background).
    pub link_url: Option<String>,
}

/// A post with its context, for the post page.
#[derive(Debug)]
pub struct Thread {
    /// From the top of the conversation down to the post's parent.
    pub ancestors: Vec<PostRecord>,
    pub post: PostRecord,
    /// The author's own follow-up posts (a thread written in one go).
    pub continuation: Vec<PostRecord>,
    /// Replies from everyone else (and the author's other replies), oldest first.
    pub replies: Vec<PostRecord>,
}

/// Which posts a timeline shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timeline<'a> {
    /// A profile's top-level posts and reposts.
    AuthorPosts(&'a str),
    /// A profile's replies.
    AuthorReplies(&'a str),
    /// A profile's posts with images.
    AuthorMedia(&'a str),
    /// Posts a profile liked, most recently liked first.
    AuthorLikes(&'a str),
    /// The viewer's bookmarks, most recently saved first.
    Bookmarks,
    /// Posts and reposts from the viewer and the accounts they follow, plus
    /// replies within that circle.
    Following,
    /// Every top-level post, newest first.
    Latest,
    /// Posts (and replies) carrying a hashtag (lowercase, without '#').
    Hashtag(&'a str),
}

#[derive(Debug, thiserror::Error)]
pub enum CreatePostError {
    #[error("the post being replied to doesn't exist")]
    ParentNotFound,
    #[error("one of the two accounts blocks the other")]
    Blocked,
    #[error("an image in post {post} wasn't found")]
    MediaNotFound { post: usize },
    #[error("the quoted post doesn't exist")]
    QuoteNotFound,
    #[error("the conversation's author limited who can reply")]
    RepliesRestricted,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

#[derive(Debug, thiserror::Error)]
pub enum DeletePostError {
    #[error("post not found")]
    NotFound,
    #[error("not the author")]
    NotAuthor,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Columns and joins shared by every post query. `?1` is always the viewer's
/// user ID (empty when logged out).
const POST_SELECT: &str = "\
    SELECT p.id, p.author_id, p.body, p.reply_to_id, p.root_id, p.created_at, p.deleted_at, \
           u.username AS author_username, u.display_name AS author_display_name, \
           u.avatar_path AS author_avatar_path, pu.username AS reply_to_username, p.quote_of_id, \
           p.reply_count, p.like_count, p.repost_count, p.quote_count, \
           EXISTS (SELECT 1 FROM likes l WHERE l.user_id = ?1 AND l.post_id = p.id) AS liked, \
           EXISTS (SELECT 1 FROM reposts r WHERE r.user_id = ?1 AND r.post_id = p.id) AS reposted, \
           EXISTS (SELECT 1 FROM bookmarks k WHERE k.user_id = ?1 AND k.post_id = p.id) AS bookmarked, \
           p.reply_policy, \
           CASE WHEN p.reply_policy = 'everyone' OR rp.author_id IS NULL OR rp.author_id = ?1 THEN 1 \
                WHEN p.reply_policy = 'following' THEN EXISTS (SELECT 1 FROM follows cf \
                     WHERE cf.follower_id = rp.author_id AND cf.followee_id = ?1) \
                ELSE EXISTS (SELECT 1 FROM mentions cm WHERE cm.post_id = rp.id AND cm.user_id = ?1) \
           END AS can_reply, \
           p.link_url, lp.title AS link_title, lp.description AS link_description, \
           lp.site_name AS link_site_name, lp.image_path AS link_image_path, \
           lp.image_width AS link_image_width, lp.image_height AS link_image_height \
    FROM posts p \
    JOIN users u ON u.id = p.author_id \
    LEFT JOIN posts pp ON pp.id = p.reply_to_id \
    LEFT JOIN users pu ON pu.id = pp.author_id \
    LEFT JOIN posts rp ON rp.id = p.root_id \
    LEFT JOIN link_previews lp ON lp.url = p.link_url AND lp.status = 'ok'";

/// Hides posts between the viewer (`?1`) and anyone either of them blocks.
const VISIBLE: &str = "NOT EXISTS (SELECT 1 FROM blocks b \
    WHERE (b.blocker_id = ?1 AND b.blocked_id = p.author_id) \
       OR (b.blocker_id = p.author_id AND b.blocked_id = ?1))";

/// A tombstone is only worth showing if something still hangs off it.
const NOT_EMPTY_TOMBSTONE: &str = "(p.deleted_at IS NULL OR EXISTS \
    (SELECT 1 FROM posts r WHERE r.reply_to_id = p.id AND r.deleted_at IS NULL))";

/// Sorts after every ULID, so "no cursor" means "from the newest".
pub(crate) const CURSOR_START: &str = "~";

/// Deepest conversation the post page walks up.
const MAX_ANCESTORS: i64 = 100;

/// Repository for `posts`. Obtain with [`Db::posts`].
pub struct Posts<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn posts(&self) -> Posts<'_> {
        Posts { db: self }
    }
}

impl Posts<'_> {
    /// One post as `viewer` sees it (`None` if missing or hidden by a block).
    /// Tombstones are returned; callers decide how to show them.
    pub async fn get(&self, viewer: &str, id: &str) -> Result<Option<PostRecord>, StorageError> {
        let sql = format!("{POST_SELECT} WHERE p.id = ?2 AND {VISIBLE}");
        let post: Option<PostRecord> = sqlx::query_as(&sql)
            .bind(viewer)
            .bind(id)
            .fetch_optional(self.db.read())
            .await?;
        let Some(post) = post else { return Ok(None) };
        Ok(self.hydrate(viewer, vec![post]).await?.pop())
    }

    /// Several posts by ID, in the order given (missing ones skipped).
    /// Whether this author already published with `client_id` (a retry,
    /// which [`Posts::create_thread`] answers with the earlier posts).
    pub async fn client_id_used(
        &self,
        author_id: &str,
        client_id: &str,
    ) -> Result<bool, StorageError> {
        let found: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM posts WHERE author_id = ? AND client_id = ?")
                .bind(author_id)
                .bind(client_id)
                .fetch_optional(self.db.read())
                .await?;
        Ok(found.is_some())
    }

    pub async fn get_many(
        &self,
        viewer: &str,
        ids: &[String],
    ) -> Result<Vec<PostRecord>, StorageError> {
        let ordered = self.fetch_many(viewer, ids).await?;
        self.hydrate(viewer, ordered).await
    }

    /// Posts by ID in the order given, without media or quotes.
    async fn fetch_many(
        &self,
        viewer: &str,
        ids: &[String],
    ) -> Result<Vec<PostRecord>, StorageError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "{POST_SELECT} WHERE p.id IN ({}) AND {VISIBLE}",
            placeholders(2, ids.len())
        );
        let mut query = sqlx::query_as::<_, PostRecord>(&sql).bind(viewer);
        for id in ids {
            query = query.bind(id);
        }
        let mut by_id: HashMap<String, PostRecord> = query
            .fetch_all(self.db.read())
            .await?
            .into_iter()
            .map(|post| (post.id.clone(), post))
            .collect();
        Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
    }

    /// Top-level posts newer than `after` from accounts `viewer` follows,
    /// newest first: what a client missed while it was disconnected.
    pub async fn following_since(
        &self,
        viewer: &str,
        after: &str,
        limit: u32,
    ) -> Result<Vec<PostRecord>, StorageError> {
        let sql = format!(
            "{POST_SELECT} WHERE p.id IN ( \
                SELECT p2.id FROM follows f JOIN posts p2 ON p2.author_id = f.followee_id \
                WHERE f.follower_id = ?1 AND p2.id > ?2 AND p2.reply_to_id IS NULL AND p2.deleted_at IS NULL \
                  AND NOT EXISTS (SELECT 1 FROM mutes m WHERE m.muter_id = ?1 AND m.muted_id = p2.author_id) \
                ORDER BY p2.id DESC LIMIT ?3) \
             AND {VISIBLE} ORDER BY p.id DESC"
        );
        Ok(sqlx::query_as(&sql)
            .bind(viewer)
            .bind(after)
            .bind(limit)
            .fetch_all(self.db.read())
            .await?)
    }

    /// A post with its ancestors, the author's continuation and its replies.
    pub async fn thread(&self, viewer: &str, id: &str) -> Result<Option<Thread>, StorageError> {
        let Some(post) = self.get(viewer, id).await? else {
            return Ok(None);
        };

        let ancestors_sql = format!(
            "WITH RECURSIVE chain(id, depth) AS ( \
                 SELECT reply_to_id, 1 FROM posts WHERE id = ?2 \
                 UNION ALL \
                 SELECT p.reply_to_id, chain.depth + 1 FROM posts p JOIN chain ON p.id = chain.id \
                 WHERE p.reply_to_id IS NOT NULL AND chain.depth < ?3 \
             ) \
             {POST_SELECT} JOIN chain c ON c.id = p.id WHERE {VISIBLE} ORDER BY c.depth DESC"
        );
        let ancestors: Vec<PostRecord> = sqlx::query_as(&ancestors_sql)
            .bind(viewer)
            .bind(id)
            .bind(MAX_ANCESTORS)
            .fetch_all(self.db.read())
            .await?;

        // Follow the author's earliest self-reply, then its earliest
        // self-reply, and so on: that's the rest of their thread.
        let continuation = if post.deleted_at.is_some() {
            Vec::new()
        } else {
            let sql = format!(
                "WITH RECURSIVE cont(id, depth) AS ( \
                     SELECT ?2, 0 \
                     UNION ALL \
                     SELECT (SELECT r.id FROM posts r \
                             WHERE r.reply_to_id = cont.id AND r.author_id = ?3 AND r.deleted_at IS NULL \
                             ORDER BY r.id LIMIT 1), cont.depth + 1 \
                     FROM cont WHERE cont.id IS NOT NULL AND cont.depth < ?4 \
                 ) \
                 {POST_SELECT} JOIN cont c ON c.id = p.id WHERE c.depth > 0 AND {VISIBLE} ORDER BY c.depth"
            );
            sqlx::query_as::<_, PostRecord>(&sql)
                .bind(viewer)
                .bind(id)
                .bind(&post.author_id)
                .bind(i64::try_from(althing_domain::post::MAX_POSTS_PER_THREAD).unwrap_or(25))
                .fetch_all(self.db.read())
                .await?
        };

        // Replies to the post or to any part of the continuation, except the
        // continuation itself.
        let mut parents: Vec<&str> = vec![id];
        parents.extend(continuation.iter().map(|p| p.id.as_str()));
        let replies_sql = format!(
            "{POST_SELECT} WHERE p.reply_to_id IN ({}) AND {VISIBLE} AND {NOT_EMPTY_TOMBSTONE} \
             ORDER BY p.id LIMIT 300",
            placeholders(2, parents.len())
        );
        let mut query = sqlx::query_as::<_, PostRecord>(&replies_sql).bind(viewer);
        for parent in &parents {
            query = query.bind(*parent);
        }
        let replies: Vec<PostRecord> = query
            .fetch_all(self.db.read())
            .await?
            .into_iter()
            .filter(|reply| !continuation.iter().any(|c| c.id == reply.id))
            .collect();

        // Load every image in one query, then split the list back up.
        let (n_ancestors, n_continuation) = (ancestors.len(), continuation.len());
        let mut all = ancestors;
        all.push(post);
        all.extend(continuation);
        all.extend(replies);
        let mut all = self.hydrate(viewer, all).await?.into_iter();

        let ancestors = all.by_ref().take(n_ancestors).collect();
        let Some(post) = all.next() else {
            return Ok(None);
        };
        let continuation = all.by_ref().take(n_continuation).collect();
        let replies = all.collect();
        Ok(Some(Thread {
            ancestors,
            post,
            continuation,
            replies,
        }))
    }

    /// A page of a timeline, newest first. `before` is the previous page's
    /// `next_cursor`.
    ///
    /// Two steps: a cheap query picks the entries' keys (merging posts with
    /// reposts, each side read newest-first from its own index), then the
    /// posts are loaded in one batch. Posts that turn out hidden or deleted
    /// are dropped from the page, but the cursor still moves past them.
    pub async fn timeline(
        &self,
        viewer: &str,
        timeline: Timeline<'_>,
        before: Option<&str>,
        limit: u32,
    ) -> Result<TimelinePage, StorageError> {
        // ?1 viewer, ?2 cursor, ?3 limit (+1 to detect a next page), ?4 author.
        const OWN_POSTS: &str =
            "SELECT id AS post_id, id AS sort_key, NULL AS reposter_id FROM posts";
        const REPOSTS: &str = "SELECT post_id, id AS sort_key, user_id AS reposter_id FROM reposts";
        let (keys_sql, author) = match timeline {
            Timeline::AuthorPosts(author) => (
                format!(
                    "SELECT * FROM ({OWN_POSTS} WHERE author_id = ?4 AND root_id = id AND deleted_at IS NULL \
                                    AND id < ?2 ORDER BY id DESC LIMIT ?3) \
                     UNION ALL \
                     SELECT * FROM ({REPOSTS} WHERE user_id = ?4 AND id < ?2 ORDER BY id DESC LIMIT ?3) \
                     ORDER BY sort_key DESC LIMIT ?3"
                ),
                Some(author),
            ),
            Timeline::AuthorReplies(author) => (
                format!(
                    "{OWN_POSTS} WHERE author_id = ?4 AND root_id <> id AND deleted_at IS NULL \
                     AND id < ?2 ORDER BY id DESC LIMIT ?3"
                ),
                Some(author),
            ),
            Timeline::AuthorMedia(author) => (
                format!(
                    "{OWN_POSTS} WHERE author_id = ?4 AND has_media = 1 AND deleted_at IS NULL \
                     AND id < ?2 ORDER BY id DESC LIMIT ?3"
                ),
                Some(author),
            ),
            Timeline::AuthorLikes(author) => (
                "SELECT post_id, id AS sort_key, NULL AS reposter_id FROM likes \
                 WHERE user_id = ?4 AND id < ?2 ORDER BY id DESC LIMIT ?3"
                    .to_owned(),
                Some(author),
            ),
            Timeline::Bookmarks => (
                "SELECT post_id, id AS sort_key, NULL AS reposter_id FROM bookmarks \
                 WHERE user_id = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3"
                    .to_owned(),
                None,
            ),
            Timeline::Following => (
                // Fan-out on read with a bounded merge: for each followed
                // account, take at most one page of its newest posts (an index
                // seek on `idx_posts_author`), then merge those and keep the
                // newest. The work depends on how many accounts you follow,
                // not on how much they've ever posted. Reposts work the same
                // way through `idx_reposts_user`.
                format!(
                    "SELECT * FROM ( \
                         SELECT p.id AS post_id, p.id AS sort_key, NULL AS reposter_id \
                         FROM follows f JOIN posts p ON p.id IN ( \
                             SELECT q.id FROM posts q LEFT JOIN posts qp ON qp.id = q.reply_to_id \
                             WHERE q.author_id = f.followee_id AND q.id < ?2 AND q.deleted_at IS NULL \
                               AND (q.reply_to_id IS NULL OR qp.author_id = ?1 OR EXISTS \
                                    (SELECT 1 FROM follows f2 WHERE f2.follower_id = ?1 AND f2.followee_id = qp.author_id)) \
                             ORDER BY q.id DESC LIMIT ?3) \
                         WHERE f.follower_id = ?1 \
                         ORDER BY p.id DESC LIMIT ?3) \
                     UNION ALL \
                     SELECT * FROM ({OWN_POSTS} WHERE author_id = ?1 AND deleted_at IS NULL AND id < ?2 \
                                    ORDER BY id DESC LIMIT ?3) \
                     UNION ALL \
                     SELECT * FROM ( \
                         SELECT r.post_id, r.id AS sort_key, r.user_id AS reposter_id \
                         FROM follows f JOIN reposts r ON r.id IN ( \
                             SELECT id FROM reposts WHERE user_id = f.followee_id AND id < ?2 \
                             ORDER BY id DESC LIMIT ?3) \
                         WHERE f.follower_id = ?1 ORDER BY r.id DESC LIMIT ?3) \
                     ORDER BY sort_key DESC LIMIT ?3"
                ),
                None,
            ),
            Timeline::Hashtag(tag) => (
                "SELECT post_id, post_id AS sort_key, NULL AS reposter_id FROM post_hashtags \
                 WHERE tag = ?4 AND post_id < ?2 ORDER BY post_id DESC LIMIT ?3"
                    .to_owned(),
                Some(tag),
            ),
            Timeline::Latest => (
                format!(
                    "{OWN_POSTS} WHERE root_id = id AND deleted_at IS NULL AND id < ?2 \
                     ORDER BY id DESC LIMIT ?3"
                ),
                None,
            ),
        };

        let mut query = sqlx::query_as::<_, FeedKey>(&keys_sql)
            .bind(viewer)
            .bind(before.unwrap_or(CURSOR_START))
            .bind(limit + 1);
        if let Some(author) = author {
            query = query.bind(author);
        }
        let mut keys = query.fetch_all(self.db.read()).await?;
        let next_cursor = if keys.len() > limit as usize {
            keys.truncate(limit as usize);
            keys.last().map(|key| key.sort_key.clone())
        } else {
            None
        };

        // Load each post once, even if it's on the page twice (posted and reposted).
        let mut post_ids: Vec<String> = Vec::with_capacity(keys.len());
        for key in &keys {
            if !post_ids.contains(&key.post_id) {
                post_ids.push(key.post_id.clone());
            }
        }
        let posts: HashMap<String, PostRecord> = self
            .get_many(viewer, &post_ids)
            .await?
            .into_iter()
            .filter(|post| post.deleted_at.is_none())
            .map(|post| (post.id.clone(), post))
            .collect();
        let reposters = self.reposters(&keys).await?;
        // Feeds skip what the viewer muted; a profile or bookmarks show it
        // (going there is asking to see it).
        let filter = match timeline {
            Timeline::Following | Timeline::Latest | Timeline::Hashtag(_) => {
                self.db.safety().filter(viewer).await?
            }
            _ => ContentFilter::default(),
        };

        let mut seen = std::collections::HashSet::new();
        let entries = keys
            .into_iter()
            .filter(|key| seen.insert(key.post_id.clone()))
            .filter_map(|key| {
                let post = posts.get(&key.post_id)?.clone();
                let reposted_by = match key.reposter_id {
                    Some(id) => Some(reposters.get(&id)?.clone()),
                    None => None,
                };
                let muted_reposter = reposted_by
                    .as_ref()
                    .is_some_and(|r| filter.mutes_user(&r.id));
                if filter.hides(&post) || muted_reposter {
                    return None;
                }
                Some(FeedEntry { post, reposted_by })
            })
            .collect();
        Ok(TimelinePage {
            entries,
            next_cursor,
        })
    }

    async fn reposters(&self, keys: &[FeedKey]) -> Result<HashMap<String, Reposter>, StorageError> {
        let mut ids: Vec<&str> = keys
            .iter()
            .filter_map(|k| k.reposter_id.as_deref())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let sql = format!(
            "SELECT id, username, display_name FROM users WHERE id IN ({})",
            placeholders(1, ids.len())
        );
        let mut query = sqlx::query_as::<_, Reposter>(&sql);
        for id in ids {
            query = query.bind(id);
        }
        Ok(query
            .fetch_all(self.db.read())
            .await?
            .into_iter()
            .map(|r| (r.id.clone(), r))
            .collect())
    }

    /// Number of live posts (including replies) by `author_id`.
    pub async fn count_by_author(&self, author_id: &str) -> Result<i64, StorageError> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM posts WHERE author_id = ? AND deleted_at IS NULL",
        )
        .bind(author_id)
        .fetch_one(self.db.read())
        .await?)
    }

    /// Writes one post, or a thread of several, atomically. With `reply_to`,
    /// the first post replies to it; each later post replies to the one
    /// before. Returns the new post IDs in order.
    ///
    /// `reply_policy` applies to a new conversation (replies follow their
    /// conversation's). With a `client_id` this account has used before,
    /// nothing is written and the earlier thread's IDs are returned: a
    /// client retrying a publish it isn't sure went through posts once.
    pub async fn create_thread(
        &self,
        author_id: &str,
        reply_to: Option<String>,
        quote_of: Option<String>,
        reply_policy: ReplyPolicy,
        client_id: Option<String>,
        posts: Vec<NewPost>,
    ) -> Result<Vec<String>, CreatePostError> {
        let author_id = author_id.to_owned();
        let ids: Vec<String> = PostId::sequence(posts.len())
            .into_iter()
            .map(|id| id.to_string())
            .collect();

        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    if let Some(client_id) = &client_id
                        && let Some(existing) = earlier_publish(conn, &author_id, client_id).await?
                    {
                        return Ok(existing);
                    }
                    let (mut parent, mut root, policy) = match reply_to {
                        Some(parent_id) => {
                            let (root, policy) =
                                check_can_reply(conn, &author_id, &parent_id).await?;
                            (Some(parent_id), Some(root), policy)
                        }
                        None => (None, None, reply_policy.as_str().to_owned()),
                    };
                    if let Some(quoted) = &quote_of {
                        check_can_quote(conn, &author_id, quoted).await?;
                    }

                    let now = now_ms();
                    for (index, (post, id)) in posts.into_iter().zip(&ids).enumerate() {
                        let root_id = root.clone().unwrap_or_else(|| id.clone());
                        // Only the first post of a thread carries the quote.
                        let quote = if index == 0 { quote_of.clone() } else { None };
                        sqlx::query(
                            "INSERT INTO posts (id, author_id, body, reply_to_id, root_id, has_media, quote_of_id, \
                                                reply_policy, client_id, link_url, created_at) \
                             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                        )
                        .bind(id)
                        .bind(&author_id)
                        .bind(post.body.as_str())
                        .bind(&parent)
                        .bind(&root_id)
                        .bind(!post.media.is_empty())
                        .bind(&quote)
                        .bind(&policy)
                        .bind(if index == 0 { client_id.as_deref() } else { None })
                        .bind(&post.link_url)
                        .bind(now)
                        .execute(&mut *conn)
                        .await
                        .map_err(StorageError::from)?;
                        if let Some(parent) = &parent {
                            bump(conn, "reply_count", parent, 1).await?;
                        }
                        if let Some(quoted) = &quote {
                            bump(conn, "quote_count", quoted, 1).await?;
                        }

                        for (position, (media_id, alt)) in post.media.iter().enumerate() {
                            let attached = sqlx::query(
                                "UPDATE media SET post_id = ?, position = ?, alt = ? \
                                 WHERE id = ? AND owner_id = ? AND post_id IS NULL",
                            )
                            .bind(id)
                            .bind(i64::try_from(position).unwrap_or(0))
                            .bind(alt.as_str())
                            .bind(media_id)
                            .bind(&author_id)
                            .execute(&mut *conn)
                            .await
                            .map_err(StorageError::from)?;
                            if attached.rows_affected() != 1 {
                                return Err(CreatePostError::MediaNotFound { post: index });
                            }
                        }

                        for username in &post.mentions {
                            sqlx::query(
                                "INSERT OR IGNORE INTO mentions (post_id, user_id) \
                                 SELECT ?, id FROM users WHERE username = ? AND id <> ?",
                            )
                            .bind(id)
                            .bind(username)
                            .bind(&author_id)
                            .execute(&mut *conn)
                            .await
                            .map_err(StorageError::from)?;
                        }

                        discovery::tag_post(conn, id, &post.hashtags, now).await?;

                        outbox::record(
                            conn,
                            "post.created",
                            json!({ "post_id": id, "author_id": author_id, "reply_to_id": parent }),
                        )
                        .await?;

                        root = Some(root_id);
                        parent = Some(id.clone());
                    }
                    Ok(ids)
                })
            })
            .await
    }

    /// Deletes a post. One with replies becomes a tombstone (text and images
    /// removed) so the conversation under it stays readable. Returns the
    /// media file paths to delete from disk.
    pub async fn delete(&self, author_id: &str, id: &str) -> Result<Vec<String>, DeletePostError> {
        let (author_id, id) = (author_id.to_owned(), id.to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    type Row = (String, Option<i64>, Option<String>, Option<String>);
                    let row: Option<Row> = sqlx::query_as(
                        "SELECT author_id, deleted_at, reply_to_id, quote_of_id FROM posts WHERE id = ?",
                    )
                    .bind(&id)
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(StorageError::from)?;
                    let (reply_to, quote_of) = match row {
                        None | Some((_, Some(_), _, _)) => return Err(DeletePostError::NotFound),
                        Some((owner, None, _, _)) if owner != author_id => {
                            return Err(DeletePostError::NotAuthor);
                        }
                        Some((_, None, reply_to, quote_of)) => (reply_to, quote_of),
                    };

                    // Counters on the posts this one pointed at.
                    if let Some(parent) = &reply_to {
                        bump(conn, "reply_count", parent, -1).await?;
                    }
                    if let Some(quoted) = &quote_of {
                        bump(conn, "quote_count", quoted, -1).await?;
                    }
                    // Engagement with a deleted post means nothing any more.
                    for table in ["likes", "reposts", "bookmarks"] {
                        sqlx::query(&format!("DELETE FROM {table} WHERE post_id = ?"))
                            .bind(&id)
                            .execute(&mut *conn)
                            .await
                            .map_err(StorageError::from)?;
                    }

                    let files: Vec<(String, String)> = sqlx::query_as(
                        "DELETE FROM media WHERE post_id = ? RETURNING full_path, feed_path",
                    )
                    .bind(&id)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(StorageError::from)?;
                    sqlx::query("DELETE FROM mentions WHERE post_id = ?")
                        .bind(&id)
                        .execute(&mut *conn)
                        .await
                        .map_err(StorageError::from)?;
                    discovery::untag_post(conn, &id).await?;
                    sqlx::query(
                        "UPDATE posts SET body = '', has_media = 0, quote_of_id = NULL, like_count = 0, \
                         repost_count = 0, deleted_at = ? WHERE id = ?",
                    )
                    .bind(now_ms())
                    .bind(&id)
                    .execute(&mut *conn)
                    .await
                    .map_err(StorageError::from)?;

                    prune_tombstones(conn, id.clone()).await?;
                    outbox::record(
                        conn,
                        "post.deleted",
                        json!({ "post_id": id, "author_id": author_id }),
                    )
                    .await?;

                    Ok(files.into_iter().flat_map(|(a, b)| [a, b]).collect())
                })
            })
            .await
    }

    /// Attaches images and quoted posts: one query for the quotes, one for
    /// every image of the posts and the quotes together.
    async fn hydrate(
        &self,
        viewer: &str,
        mut posts: Vec<PostRecord>,
    ) -> Result<Vec<PostRecord>, StorageError> {
        if posts.is_empty() {
            return Ok(posts);
        }
        let mut quote_ids: Vec<String> =
            posts.iter().filter_map(|p| p.quote_of_id.clone()).collect();
        quote_ids.sort_unstable();
        quote_ids.dedup();
        let mut quotes = self.fetch_many(viewer, &quote_ids).await?;
        quotes.retain(|quote| quote.deleted_at.is_none());

        let ids: Vec<&str> = posts
            .iter()
            .chain(quotes.iter())
            .map(|p| p.id.as_str())
            .collect();
        let sql = format!(
            "SELECT {MEDIA_COLUMNS} FROM media WHERE post_id IN ({}) ORDER BY position",
            placeholders(1, ids.len())
        );
        let mut query = sqlx::query_as::<_, MediaRecord>(&sql);
        for id in &ids {
            query = query.bind(*id);
        }
        let mut by_post: HashMap<String, Vec<MediaRecord>> = HashMap::new();
        for media in query.fetch_all(self.db.read()).await? {
            if let Some(post_id) = media.post_id.clone() {
                by_post.entry(post_id).or_default().push(media);
            }
        }

        let quotes: HashMap<String, PostRecord> = quotes
            .into_iter()
            .map(|mut quote| {
                quote.media = by_post.get(&quote.id).cloned().unwrap_or_default();
                (quote.id.clone(), quote)
            })
            .collect();
        for post in &mut posts {
            post.media = by_post.get(&post.id).cloned().unwrap_or_default();
            post.quote = post
                .quote_of_id
                .as_ref()
                .and_then(|id| quotes.get(id))
                .map(|quote| Box::new(quote.clone()));
        }
        Ok(posts)
    }
}

/// Adds `delta` to one of a post's stored counters, never going below zero.
pub(crate) async fn bump(
    conn: &mut SqliteConnection,
    column: &'static str,
    post_id: &str,
    delta: i64,
) -> Result<(), StorageError> {
    sqlx::query(&format!(
        "UPDATE posts SET {column} = MAX(0, {column} + ?) WHERE id = ?"
    ))
    .bind(delta)
    .bind(post_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Checks a post can be quoted: it exists, isn't deleted, and neither
/// account blocks the other.
async fn check_can_quote(
    conn: &mut SqliteConnection,
    author_id: &str,
    quoted_id: &str,
) -> Result<(), CreatePostError> {
    let visible: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM posts p WHERE p.id = ?2 AND p.deleted_at IS NULL \
         AND NOT EXISTS (SELECT 1 FROM blocks b WHERE (b.blocker_id = ?1 AND b.blocked_id = p.author_id) \
                         OR (b.blocker_id = p.author_id AND b.blocked_id = ?1)))",
    )
    .bind(author_id)
    .bind(quoted_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(StorageError::from)?;
    if visible {
        Ok(())
    } else {
        Err(CreatePostError::QuoteNotFound)
    }
}

/// Checks the parent can be replied to and returns its conversation root.
/// The thread `client_id` started, if this author already published one with
/// it: its posts share the first one's conversation, author and timestamp.
async fn earlier_publish(
    conn: &mut SqliteConnection,
    author_id: &str,
    client_id: &str,
) -> Result<Option<Vec<String>>, CreatePostError> {
    let first: Option<(String, String, i64)> = sqlx::query_as(
        "SELECT id, root_id, created_at FROM posts WHERE author_id = ? AND client_id = ?",
    )
    .bind(author_id)
    .bind(client_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(StorageError::from)?;
    let Some((first_id, root_id, created_at)) = first else {
        return Ok(None);
    };
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM posts WHERE root_id = ? AND author_id = ? AND created_at = ? AND id >= ? \
         ORDER BY id",
    )
    .bind(&root_id)
    .bind(author_id)
    .bind(created_at)
    .bind(&first_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(StorageError::from)?;
    Ok(Some(ids))
}

/// Checks `author_id` may reply to `parent_id`: it exists, no block between
/// them, and the conversation's reply policy lets them. Returns the
/// conversation's root and policy.
async fn check_can_reply(
    conn: &mut SqliteConnection,
    author_id: &str,
    parent_id: &str,
) -> Result<(String, String), CreatePostError> {
    let parent: Option<(String, String)> =
        sqlx::query_as("SELECT root_id, author_id FROM posts WHERE id = ? AND deleted_at IS NULL")
            .bind(parent_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(StorageError::from)?;
    let Some((root_id, parent_author)) = parent else {
        return Err(CreatePostError::ParentNotFound);
    };

    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM blocks \
         WHERE (blocker_id = ?1 AND blocked_id = ?2) OR (blocker_id = ?2 AND blocked_id = ?1))",
    )
    .bind(author_id)
    .bind(&parent_author)
    .fetch_one(&mut *conn)
    .await
    .map_err(StorageError::from)?;
    if blocked {
        return Err(CreatePostError::Blocked);
    }

    // The policy is the root's (replies carry a copy). A root deleted
    // outright leaves the conversation open.
    let root: Option<(String, String)> =
        sqlx::query_as("SELECT reply_policy, author_id FROM posts WHERE id = ?")
            .bind(&root_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(StorageError::from)?;
    let Some((policy, root_author)) = root else {
        return Ok((root_id, ReplyPolicy::Everyone.as_str().to_owned()));
    };
    let allowed = match ReplyPolicy::from_db(&policy) {
        _ if root_author == author_id => true,
        ReplyPolicy::Everyone => true,
        ReplyPolicy::Following => sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM follows WHERE follower_id = ? AND followee_id = ?)",
        )
        .bind(&root_author)
        .bind(author_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(StorageError::from)?,
        ReplyPolicy::Mentioned => sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM mentions WHERE post_id = ? AND user_id = ?)",
        )
        .bind(&root_id)
        .bind(author_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(StorageError::from)?,
    };
    if !allowed {
        return Err(CreatePostError::RepliesRestricted);
    }
    Ok((root_id, policy))
}

/// Removes tombstones nothing hangs off any more, starting at `id` and
/// walking up the conversation.
async fn prune_tombstones(conn: &mut SqliteConnection, id: String) -> Result<(), StorageError> {
    let mut next = Some(id);
    while let Some(id) = next.take() {
        let removed: Option<Option<String>> = sqlx::query_scalar(
            "DELETE FROM posts WHERE id = ? AND deleted_at IS NOT NULL \
             AND NOT EXISTS (SELECT 1 FROM posts r WHERE r.reply_to_id = posts.id) \
             RETURNING reply_to_id",
        )
        .bind(&id)
        .fetch_optional(&mut *conn)
        .await?;
        next = removed.flatten();
    }
    Ok(())
}

/// `?start, ?start+1, …` for `count` numbered parameters.
pub(crate) fn placeholders(start: usize, count: usize) -> String {
    (start..start + count)
        .map(|n| format!("?{n}"))
        .collect::<Vec<_>>()
        .join(", ")
}
