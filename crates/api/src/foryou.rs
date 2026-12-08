//! The For You feed: gather candidates, rank them, page through the result.
//!
//! A ranked feed has no natural cursor (scores change every minute), so
//! each "session" is ranked once and kept in memory: the first page builds
//! it, and later pages read further into the same list, so scrolling never
//! repeats or skips a post. Pulling to refresh (a request without a cursor)
//! ranks again.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use althing_analytics::InterestProfile;
use althing_domain::time::now_ms;
use althing_ranking::{Candidate, Interests, Ranked, rank};
use althing_storage::StorageError;

use crate::AppState;

const HOUR_MS: i64 = 60 * 60 * 1000;
const DAY_MS: i64 = 24 * HOUR_MS;

/// How many posts one session ranks (the feed ends after them).
pub const SESSION_LENGTH: usize = 300;
/// How long a session can be paged through.
const SESSION_TTL: Duration = Duration::from_secs(30 * 60);
/// How long after a new session a cursor from the one it replaced is read
/// from the new one.
const REPLACED_GRACE: Duration = Duration::from_secs(60);
/// How long the everyone-sees-the-same "popular" list is reused.
const POPULAR_TTL: Duration = Duration::from_secs(60);
/// Sessions kept at most (oldest dropped first).
const MAX_SESSIONS: usize = 10_000;

/// A ranked feed being paged through.
#[derive(Clone)]
pub struct Session {
    pub id: String,
    pub items: Arc<Vec<Ranked>>,
}

struct Entry {
    session: Session,
    built: Instant,
}

/// In-memory state of the For You feed.
#[derive(Default)]
pub struct ForYouState {
    sessions: Mutex<HashMap<String, Entry>>,
    popular: Mutex<Option<(Instant, Arc<Vec<String>>)>>,
}

impl ForYouState {
    /// `viewer`'s session `id`, if it's still live. A cursor from a session
    /// that was just replaced (a client refetching all its loaded pages:
    /// the first page ranked anew, then later pages still carry the old
    /// session's cursor) continues in the replacement, so the pages fit
    /// together instead of each ranking again.
    pub fn session(&self, viewer: &str, id: &str) -> Option<Session> {
        let sessions = self.sessions.lock().ok()?;
        let entry = sessions.get(viewer)?;
        let age = entry.built.elapsed();
        (age < SESSION_TTL && (entry.session.id == id || age < REPLACED_GRACE))
            .then(|| entry.session.clone())
    }

    fn store(&self, viewer: &str, items: Vec<Ranked>) -> Session {
        let session = Session {
            id: format!("{:x}", rand_u64()),
            items: Arc::new(items),
        };
        if let Ok(mut sessions) = self.sessions.lock() {
            if sessions.len() >= MAX_SESSIONS {
                sessions.retain(|_, entry| entry.built.elapsed() < SESSION_TTL);
                if sessions.len() >= MAX_SESSIONS {
                    sessions.clear();
                }
            }
            sessions.insert(
                viewer.to_owned(),
                Entry {
                    session: session.clone(),
                    built: Instant::now(),
                },
            );
        }
        session
    }
}

/// Session IDs only need to differ between rebuilds; they aren't secrets.
fn rand_u64() -> u64 {
    use std::hash::{BuildHasher, RandomState};
    RandomState::new().hash_one(Instant::now())
}

/// The popular list, rebuilt at most once a minute for everyone.
async fn popular(state: &AppState) -> Result<Arc<Vec<String>>, StorageError> {
    let cache = &state.for_you().popular;
    if let Some((built, ids)) = cache.lock().ok().and_then(|c| c.clone())
        && built.elapsed() < POPULAR_TTL
    {
        return Ok(ids);
    }
    let mut ids = state.db().for_you().popular(2 * DAY_MS, 200).await?;
    // A quiet instance: look further back.
    if ids.len() < 100 {
        ids = state.db().for_you().popular(14 * DAY_MS, 200).await?;
    }
    let ids = Arc::new(ids);
    if let Ok(mut cached) = cache.lock() {
        *cached = Some((Instant::now(), Arc::clone(&ids)));
    }
    Ok(ids)
}

/// What `viewer` engages with, from the analytics snapshot (empty if there
/// isn't one yet).
async fn interests(state: &AppState, viewer: &str) -> InterestProfile {
    let analytics = state.discovery().analytics();
    let viewer = viewer.to_owned();
    let now = now_ms();
    match tokio::task::spawn_blocking(move || analytics.interests(&viewer, now)).await {
        Ok(Ok(profile)) => profile,
        Ok(Err(error)) => {
            tracing::warn!(%error, "couldn't read interests");
            InterestProfile::default()
        }
        Err(error) => {
            tracing::warn!(%error, "interest task failed");
            InterestProfile::default()
        }
    }
}

/// Ranks a new For You session for `viewer` and keeps it for paging.
pub async fn build(state: &AppState, viewer: &str) -> Result<Session, StorageError> {
    let started = Instant::now();
    let db = state.db().for_you();

    // Gather: four sources, each a bounded index scan.
    let following: HashSet<String> = db.following(viewer).await?.into_iter().collect();
    let in_network = db.from_following(viewer, 3 * DAY_MS, 400).await?;
    let social = db.liked_by_following(viewer, 2 * DAY_MS, 300).await?;
    let popular = popular(state).await?;
    let profile = interests(state, viewer).await;
    let top_tags: Vec<String> = profile
        .tags
        .iter()
        .take(5)
        .map(|(t, _)| t.clone())
        .collect();
    let topical = db.tagged(&top_tags, 3 * DAY_MS, 30).await?;

    let mut ids: Vec<String> =
        Vec::with_capacity(in_network.len() + social.len() + popular.len() + topical.len());
    ids.extend(in_network);
    ids.extend(social.iter().map(|s| s.post_id.clone()));
    ids.extend(popular.iter().cloned());
    ids.extend(topical);
    ids.sort_unstable();
    ids.dedup();

    // Features of what survived the filters (own posts, already liked, blocked...).
    let rows = db.candidates(viewer, &ids).await?;
    let row_ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let mut tags = db.hashtags(&row_ids).await?;
    let social: HashMap<String, (i64, String)> = social
        .into_iter()
        .map(|s| (s.post_id, (s.likers, s.liker_id)))
        .collect();

    let candidates: Vec<Candidate> = rows
        .into_iter()
        .map(|row| {
            let proof = social.get(&row.id);
            Candidate {
                hashtags: tags.remove(&row.id).unwrap_or_default(),
                in_network: following.contains(&row.author_id),
                liked_by_following: proof.map_or(0, |(n, _)| *n),
                liked_by: proof.map(|(_, who)| who.clone()),
                post_id: row.id,
                author_id: row.author_id,
                created_at: row.created_at,
                likes: row.like_count,
                reposts: row.repost_count,
                replies: row.reply_count,
                has_media: row.has_media,
            }
        })
        .collect();
    let candidate_count = candidates.len();

    let interests = Interests {
        authors: profile.authors.into_iter().collect(),
        tags: profile.tags.into_iter().collect(),
    };
    let ranked = rank(candidates, &interests, now_ms(), SESSION_LENGTH);
    tracing::debug!(
        candidates = candidate_count,
        ranked = ranked.len(),
        elapsed = ?started.elapsed(),
        "ranked a For You session"
    );
    Ok(state.for_you().store(viewer, ranked))
}
