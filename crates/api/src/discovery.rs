//! Discovery's moving parts: the search indexer and the analytics snapshots.
//!
//! * The **indexer** follows the outbox log by sequence number. Indexing is
//!   at-least-once: an event may be applied twice after a crash, which is
//!   harmless because every change is an upsert or delete by ID that
//!   re-reads the row from SQLite. Each Tantivy commit records the last
//!   applied position, and so does `outbox_cursors` (after the commit), so
//!   processed events aren't deleted before the indexer has seen them.
//! * **Analytics** copies SQLite into DuckDB every few minutes and caches
//!   the trends computed from it.

use std::{
    path::Path,
    sync::{Arc, RwLock},
    time::Duration,
};

use althing_analytics::{
    Analytics, FollowRow, HashtagUse, INTEREST_WINDOW_MS, LikeRow, PostRow, Trend,
};
use althing_domain::{ids::ulid_floor, time::now_ms};
use althing_search::{IndexedPost, IndexedUser, SearchIndex};
use althing_storage::{
    StorageError,
    discovery::{PostDoc, UserDoc},
    outbox::OutboxEvent,
};
use tokio::sync::{Mutex, watch};

use crate::AppState;

/// The name under which the indexer records its outbox position.
const INDEXER: &str = "search";

/// Events applied per index commit.
const LOG_BATCH: u32 = 500;

/// Rows read from SQLite per page, when rebuilding or snapshotting.
const PAGE: u32 = 5_000;

/// How often analytics snapshots are taken.
pub const SNAPSHOT_INTERVAL: Duration = Duration::from_secs(10 * 60);

/// Trends kept in the cache (more than any page shows).
const TRENDS_CACHED: usize = 30;

#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    #[error(transparent)]
    Search(#[from] althing_search::SearchError),
    #[error(transparent)]
    Analytics(#[from] althing_analytics::AnalyticsError),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("background task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
}

/// Search and analytics, shared by the handlers and the background jobs.
pub struct Discovery {
    search: Arc<SearchIndex>,
    analytics: Arc<Analytics>,
    /// The outbox position the index covers; `None` until built. Locked for
    /// a whole sync, so only one runs at a time.
    indexed: Mutex<Option<i64>>,
    trends: RwLock<Arc<Vec<Trend>>>,
}

impl std::fmt::Debug for Discovery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Discovery").finish_non_exhaustive()
    }
}

impl Discovery {
    /// Opens the search index in `search_dir` and the analytics snapshot in
    /// `analytics_dir`.
    pub fn open(search_dir: &Path, analytics_dir: &Path) -> Result<Self, DiscoveryError> {
        let (search, indexed) = SearchIndex::open(search_dir)?;
        let analytics = Analytics::open(analytics_dir)?;
        let trends = match analytics.info() {
            Some(info) => analytics.trending(info.taken_at, TRENDS_CACHED)?,
            None => Vec::new(),
        };
        Ok(Self {
            search: Arc::new(search),
            analytics: Arc::new(analytics),
            indexed: Mutex::new(indexed),
            trends: RwLock::new(Arc::new(trends)),
        })
    }

    #[must_use]
    pub fn search(&self) -> Arc<SearchIndex> {
        Arc::clone(&self.search)
    }

    #[must_use]
    pub fn analytics(&self) -> Arc<Analytics> {
        Arc::clone(&self.analytics)
    }

    /// Trends as of the last snapshot.
    #[must_use]
    pub fn trends(&self) -> Arc<Vec<Trend>> {
        self.trends
            .read()
            .map(|trends| Arc::clone(&trends))
            .unwrap_or_default()
    }
}

// ------------------------------------------------------------------ indexer

fn post_doc(doc: PostDoc) -> IndexedPost {
    IndexedPost {
        hashtags: doc.hashtags(),
        id: doc.id,
        author_id: doc.author_id,
        body: doc.body,
        created_at: doc.created_at,
        is_reply: doc.is_reply,
    }
}

fn user_doc(doc: UserDoc) -> IndexedUser {
    IndexedUser {
        id: doc.id,
        username: doc.username,
        display_name: doc.display_name,
        bio: doc.bio,
        followers: doc.followers,
    }
}

/// Runs blocking index work off the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, DiscoveryError> + Send + 'static,
) -> Result<T, DiscoveryError> {
    tokio::task::spawn_blocking(work).await?
}

/// Brings the search index up to date: builds it from scratch if needed,
/// then applies every outbox event since. Returns the position reached.
pub async fn sync_search(state: &AppState) -> Result<i64, DiscoveryError> {
    let discovery = state.discovery();
    let mut indexed = discovery.indexed.lock().await;
    let mut seq = match *indexed {
        Some(seq) => seq,
        None => {
            let seq = rebuild(state).await?;
            *indexed = Some(seq);
            seq
        }
    };
    loop {
        let events = state.db().outbox().since(seq, LOG_BATCH).await?;
        let Some(last) = events.last().map(|event| event.seq) else {
            return Ok(seq);
        };
        let full = events.len() == LOG_BATCH as usize;
        let changes = load_changes(state, &events).await?;
        let search = discovery.search();
        blocking(move || {
            for change in changes {
                match change {
                    Change::Post(post) => search.upsert_post(&post)?,
                    Change::DeletePost(id) => search.delete_post(&id)?,
                    Change::User(user) => search.upsert_user(&user)?,
                }
            }
            search.commit(last)?;
            Ok(())
        })
        .await?;
        seq = last;
        *indexed = Some(seq);
        state.db().outbox().save_cursor(INDEXER, seq).await?;
        if !full {
            return Ok(seq);
        }
    }
}

enum Change {
    Post(IndexedPost),
    DeletePost(String),
    User(IndexedUser),
}

/// What the index must do for `events`, reading current rows from SQLite
/// (so replaying an old event writes today's version, never a stale one).
async fn load_changes(
    state: &AppState,
    events: &[OutboxEvent],
) -> Result<Vec<Change>, StorageError> {
    let discovery = state.db().discovery();
    let mut changes = Vec::new();
    for event in events {
        match event.kind.as_str() {
            "post.created" | "post.deleted" => {
                let Some(id) = event.field("post_id") else {
                    continue;
                };
                changes.push(match discovery.post_doc(&id).await? {
                    Some(doc) => Change::Post(post_doc(doc)),
                    None => Change::DeletePost(id),
                });
            }
            "user.created" | "user.updated" => {
                let Some(id) = event.field("user_id") else {
                    continue;
                };
                if let Some(doc) = discovery.user_doc(&id).await? {
                    changes.push(Change::User(user_doc(doc)));
                }
            }
            // The follower count is part of the account's ranking.
            "follow.created" | "follow.deleted" => {
                let Some(id) = event.field("followee_id") else {
                    continue;
                };
                if let Some(doc) = discovery.user_doc(&id).await? {
                    changes.push(Change::User(user_doc(doc)));
                }
            }
            _ => {}
        }
    }
    Ok(changes)
}

/// Indexes every account and live post. Returns the outbox position the
/// result covers: read *before* scanning, so anything written during the
/// scan is replayed from the log afterwards.
async fn rebuild(state: &AppState) -> Result<i64, DiscoveryError> {
    let started = std::time::Instant::now();
    let seq = state.db().outbox().last_seq().await?;
    let search = state.discovery().search();
    {
        let search = Arc::clone(&search);
        blocking(move || Ok(search.clear()?)).await?;
    }

    let discovery = state.db().discovery();
    let mut after = String::new();
    loop {
        let users = discovery.user_docs_after(&after, PAGE).await?;
        let Some(last) = users.last() else { break };
        after.clone_from(&last.id);
        let search = Arc::clone(&search);
        blocking(move || {
            for user in users {
                search.upsert_user(&user_doc(user))?;
            }
            Ok(())
        })
        .await?;
    }
    let mut after = String::new();
    loop {
        let posts = discovery.post_docs_after(&after, PAGE).await?;
        let Some(last) = posts.last() else { break };
        after.clone_from(&last.id);
        let search = Arc::clone(&search);
        blocking(move || {
            for post in posts {
                search.upsert_post(&post_doc(post))?;
            }
            Ok(())
        })
        .await?;
    }
    let (posts, users) = {
        let search = Arc::clone(&search);
        blocking(move || {
            search.commit(seq)?;
            Ok(search.counts())
        })
        .await?
    };
    state.db().outbox().save_cursor(INDEXER, seq).await?;
    tracing::info!(posts, users, elapsed = ?started.elapsed(), "built the search index");
    Ok(seq)
}

/// Fallback wake-up, for events written by another process (the seed tool).
const INDEX_POLL: Duration = Duration::from_secs(5);

/// Keeps the search index current until `shutdown` fires.
pub async fn run_indexer(state: AppState, mut shutdown: watch::Receiver<()>) {
    let mut committed = state.db().writer().commit_signal();
    loop {
        if let Err(error) = sync_search(&state).await {
            tracing::warn!(%error, "search indexing failed; retrying");
        }
        tokio::select! {
            Ok(()) = committed.changed() => {
                // Let a burst of writes land before indexing them together.
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            () = tokio::time::sleep(INDEX_POLL) => {}
            _ = shutdown.changed() => break,
        }
    }
    tracing::debug!("search indexer stopped");
}

// ---------------------------------------------------------------- analytics

/// Runs one-off maintenance tasks that are still pending: extracting the
/// hashtags of posts written before hashtags were recorded.
pub async fn run_pending_tasks(state: &AppState) -> Result<(), StorageError> {
    let discovery = state.db().discovery();
    if discovery.task_pending("backfill_hashtags").await? {
        let started = std::time::Instant::now();
        let posts = discovery.backfill_hashtags().await?;
        tracing::info!(posts, elapsed = ?started.elapsed(), "backfilled hashtags");
    }
    Ok(())
}

/// Copies the posts, hashtag uses and follows into a new analytics
/// snapshot, then refreshes the cached trends.
pub async fn snapshot(state: &AppState) -> Result<(), DiscoveryError> {
    let started = std::time::Instant::now();
    let taken_at = now_ms();
    let analytics = state.discovery().analytics();
    let mut staging = {
        let analytics = Arc::clone(&analytics);
        blocking(move || Ok(analytics.begin_snapshot()?)).await?
    };
    let db = state.db().discovery();

    let mut after = String::new();
    loop {
        let rows = db.export_posts(&after, PAGE).await?;
        let Some(last) = rows.last() else { break };
        after.clone_from(&last.id);
        let rows: Vec<PostRow> = rows
            .into_iter()
            .map(|r| PostRow {
                id: r.id,
                author_id: r.author_id,
                created_at: r.created_at,
                is_reply: r.is_reply,
            })
            .collect();
        staging = blocking(move || {
            staging.append_posts(&rows)?;
            Ok(staging)
        })
        .await?;
    }

    let mut after = (String::new(), String::new());
    loop {
        let rows = db.export_hashtag_uses((&after.0, &after.1), PAGE).await?;
        let Some(last) = rows.last() else { break };
        after = (last.tag.clone(), last.post_id.clone());
        let rows: Vec<HashtagUse> = rows
            .into_iter()
            .map(|r| HashtagUse {
                tag: r.tag,
                post_id: r.post_id,
                created_at: r.created_at,
            })
            .collect();
        staging = blocking(move || {
            staging.append_hashtag_uses(&rows)?;
            Ok(staging)
        })
        .await?;
    }

    let mut after = (String::new(), String::new());
    loop {
        let rows = db.export_follows((&after.0, &after.1), PAGE).await?;
        let Some(last) = rows.last() else { break };
        after = (last.follower_id.clone(), last.followee_id.clone());
        let rows: Vec<FollowRow> = rows
            .into_iter()
            .map(|r| FollowRow {
                follower_id: r.follower_id,
                followee_id: r.followee_id,
            })
            .collect();
        staging = blocking(move || {
            staging.append_follows(&rows)?;
            Ok(staging)
        })
        .await?;
    }

    // Likes of the interest window only: a range scan of the like IDs.
    let mut after = ulid_floor(taken_at - INTEREST_WINDOW_MS);
    loop {
        let rows = db.export_likes(&after, PAGE).await?;
        let Some(last) = rows.last() else { break };
        after.clone_from(&last.id);
        let rows: Vec<LikeRow> = rows
            .into_iter()
            .map(|r| LikeRow {
                user_id: r.user_id,
                post_id: r.post_id,
                created_at: r.created_at,
            })
            .collect();
        staging = blocking(move || {
            staging.append_likes(&rows)?;
            Ok(staging)
        })
        .await?;
    }

    let (info, trends) = blocking(move || {
        let info = staging.finish(taken_at)?;
        let trends = analytics.trending(taken_at, TRENDS_CACHED)?;
        Ok((info, trends))
    })
    .await?;
    if let Ok(mut cached) = state.discovery().trends.write() {
        *cached = Arc::new(trends);
    }
    tracing::info!(
        posts = info.posts,
        hashtag_uses = info.hashtag_uses,
        follows = info.follows,
        likes = info.likes,
        elapsed = ?started.elapsed(),
        "took an analytics snapshot"
    );
    Ok(())
}

/// Runs pending maintenance tasks, then takes analytics snapshots every
/// [`SNAPSHOT_INTERVAL`] until `shutdown` fires.
pub async fn run_analytics(state: AppState, mut shutdown: watch::Receiver<()>) {
    if let Err(error) = run_pending_tasks(&state).await {
        tracing::error!(%error, "maintenance task failed");
    }
    let mut interval = tokio::time::interval(SNAPSHOT_INTERVAL);
    loop {
        tokio::select! {
            _ = interval.tick() => {
                if let Err(error) = snapshot(&state).await {
                    tracing::warn!(%error, "analytics snapshot failed");
                }
            }
            _ = shutdown.changed() => break,
        }
    }
    tracing::debug!("analytics stopped");
}
