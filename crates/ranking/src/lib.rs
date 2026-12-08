//! The For You ranking pipeline: gather → score → diversify.
//!
//! *Gathering* happens elsewhere (index scans in `althing-storage`, interest
//! profiles from `althing-analytics`); this crate gets the candidates with
//! their features and decides the order. It does no I/O, so it's
//! deterministic, unit-tested, and benchmarked on its own.
//!
//! **Scoring** multiplies how good a post is by how relevant it is to you:
//!
//! ```text
//! quality   = (0.5 + ln(1 + likes + 2·reposts + 1.5·replies)) · 0.5^(age / 24 h)
//! relevance = 1 + 1.2·author affinity + 1.0·social proof + 0.8·topic interest
//!               + 0.6·(you follow the author) + 0.15·(has images)
//! score     = quality · relevance
//! ```
//!
//! The log keeps a viral post from drowning everything; the half-life keeps
//! the feed fresh; affinities come from what you liked over the last month.
//!
//! **Diversifying** picks posts greedily by score, but each further post by
//! an author already picked counts for 0.55× less (so a prolific account
//! can't fill the screen), the same author never appears twice in a row,
//! and no more than three recommendations from outside your network come in
//! a row while posts from people you follow are left.

use std::collections::HashMap;

/// A post that might be shown, with what ranking needs to know about it.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub post_id: String,
    pub author_id: String,
    /// Milliseconds since the Unix epoch.
    pub created_at: i64,
    pub likes: i64,
    pub reposts: i64,
    pub replies: i64,
    pub has_media: bool,
    /// Lowercase, without '#'.
    pub hashtags: Vec<String>,
    /// The viewer follows the author.
    pub in_network: bool,
    /// How many accounts the viewer follows liked it, and one of them.
    pub liked_by_following: i64,
    pub liked_by: Option<String>,
}

/// What the viewer engages with, each weight between 0 and 1.
#[derive(Debug, Clone, Default)]
pub struct Interests {
    pub authors: HashMap<String, f64>,
    pub tags: HashMap<String, f64>,
}

/// Why a recommendation (a post from outside your network) is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// Accounts you follow liked it (one of them).
    LikedBy(String),
    /// It's about a topic you engage with.
    Topic(String),
    /// It's doing well with everyone.
    Popular,
}

/// A post in its final position.
#[derive(Debug, Clone, PartialEq)]
pub struct Ranked {
    pub post_id: String,
    pub author_id: String,
    pub score: f64,
    /// `None` for posts from people you follow.
    pub reason: Option<Reason>,
}

/// How much a further post by the same author is worth, per post already picked.
pub const AUTHOR_DECAY: f64 = 0.55;
/// Most recommendations in a row while posts you follow are left.
pub const MAX_OUT_OF_NETWORK_RUN: usize = 3;
/// Freshness halves every this many hours.
pub const HALF_LIFE_HOURS: f64 = 24.0;

const HOUR_MS: f64 = 3_600_000.0;

#[expect(clippy::cast_precision_loss, reason = "counts are far below 2^52")]
fn f(n: i64) -> f64 {
    n.max(0) as f64
}

/// A candidate's score and, for recommendations, why it's shown.
#[must_use]
pub fn score(candidate: &Candidate, interests: &Interests, now: i64) -> (f64, Option<Reason>) {
    let age_hours = f(now - candidate.created_at) / HOUR_MS;
    let freshness = 0.5_f64.powf(age_hours / HALF_LIFE_HOURS);
    let engagement =
        (1.0 + f(candidate.likes) + 2.0 * f(candidate.reposts) + 1.5 * f(candidate.replies)).ln();
    let quality = (0.5 + engagement) * freshness;

    let affinity = interests
        .authors
        .get(&candidate.author_id)
        .copied()
        .unwrap_or(0.0);
    // Saturates at ten follows liking it.
    let social = ((1.0 + f(candidate.liked_by_following)).ln() / 11_f64.ln()).min(1.0);
    let topic = candidate
        .hashtags
        .iter()
        .filter_map(|tag| interests.tags.get(tag).map(|weight| (tag, *weight)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let topic_weight = topic.map_or(0.0, |(_, weight)| weight);

    let relevance = 1.0
        + 1.2 * affinity
        + 1.0 * social
        + 0.8 * topic_weight
        + if candidate.in_network { 0.6 } else { 0.0 }
        + if candidate.has_media { 0.15 } else { 0.0 };

    let reason = if candidate.in_network {
        None
    } else if let (true, Some(liker)) = (candidate.liked_by_following > 0, &candidate.liked_by) {
        Some(Reason::LikedBy(liker.clone()))
    } else if let Some((tag, _)) = topic.filter(|(_, weight)| *weight >= 0.2) {
        Some(Reason::Topic(tag.clone()))
    } else {
        Some(Reason::Popular)
    };
    (quality * relevance, reason)
}

struct Scored {
    candidate: Candidate,
    score: f64,
    reason: Option<Reason>,
}

/// Scores `candidates` (duplicates by post ID are merged first) and returns
/// at most `limit` of them in feed order.
#[must_use]
pub fn rank(
    candidates: Vec<Candidate>,
    interests: &Interests,
    now: i64,
    limit: usize,
) -> Vec<Ranked> {
    // Sources overlap (a followed account's post may also be popular).
    let mut unique: HashMap<String, Candidate> = HashMap::with_capacity(candidates.len());
    for candidate in candidates {
        match unique.get_mut(&candidate.post_id) {
            Some(existing) => merge(existing, candidate),
            None => {
                unique.insert(candidate.post_id.clone(), candidate);
            }
        }
    }

    let mut pool: Vec<Scored> = unique
        .into_values()
        .map(|candidate| {
            let (score, reason) = score(&candidate, interests, now);
            Scored {
                candidate,
                score,
                reason,
            }
        })
        .collect();
    // Best first; ties by newest post, so the order is deterministic.
    pool.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.candidate.post_id.cmp(&a.candidate.post_id))
    });
    diversify(pool, limit)
}

/// Combines what two sources know about the same post.
fn merge(existing: &mut Candidate, other: Candidate) {
    existing.in_network |= other.in_network;
    if other.liked_by_following > existing.liked_by_following {
        existing.liked_by_following = other.liked_by_following;
        existing.liked_by = other.liked_by;
    }
    if existing.hashtags.is_empty() {
        existing.hashtags = other.hashtags;
    }
}

/// Greedy selection with an author penalty and two ordering rules.
///
/// Each step takes the remaining post with the best *adjusted* score
/// (score × [`AUTHOR_DECAY`]^posts already picked from its author) that
/// breaks no rule. The pool is sorted by raw score and adjusting only ever
/// lowers a score, so the scan stops as soon as a raw score can't beat the
/// best adjusted one found: usually after a handful of posts.
fn diversify(pool: Vec<Scored>, limit: usize) -> Vec<Ranked> {
    let mut picked: Vec<Ranked> = Vec::with_capacity(limit.min(pool.len()));
    let mut per_author: HashMap<String, i32> = HashMap::new();
    let mut in_network_left = pool.iter().filter(|s| s.candidate.in_network).count();
    let mut out_run = 0_usize;
    // Picked posts leave a hole (`None`) rather than being removed, so a
    // pick is O(1); `head` skips the holes at the front.
    let mut remaining = pool.len();
    let mut pool: Vec<Option<Scored>> = pool.into_iter().map(Some).collect();
    let mut head = 0;

    while picked.len() < limit && remaining > 0 {
        while pool[head].is_none() {
            head += 1;
        }
        let previous_author = picked.last().map(|r| r.author_id.as_str());
        let mut best: Option<(usize, f64)> = None;
        for (index, item) in pool.iter().enumerate().skip(head) {
            let Some(item) = item else { continue };
            if best.is_some_and(|(_, best_score)| item.score <= best_score) {
                break;
            }
            let candidate = &item.candidate;
            if previous_author == Some(candidate.author_id.as_str()) && remaining > 1 {
                continue;
            }
            if !candidate.in_network && out_run >= MAX_OUT_OF_NETWORK_RUN && in_network_left > 0 {
                continue;
            }
            let count = per_author.get(&candidate.author_id).copied().unwrap_or(0);
            let adjusted = item.score * AUTHOR_DECAY.powi(count);
            if best.is_none_or(|(_, best_score)| adjusted > best_score) {
                best = Some((index, adjusted));
            }
        }
        // Every remaining post breaks a rule (say, one author left): relax.
        let index = best.map_or(head, |(index, _)| index);
        let Some(item) = pool[index].take() else {
            unreachable!("the scan only picks live entries")
        };
        remaining -= 1;
        if item.candidate.in_network {
            in_network_left -= 1;
            out_run = 0;
        } else {
            out_run += 1;
        }
        *per_author
            .entry(item.candidate.author_id.clone())
            .or_default() += 1;
        picked.push(Ranked {
            score: best.map_or(item.score, |(_, adjusted)| adjusted),
            post_id: item.candidate.post_id,
            author_id: item.candidate.author_id,
            reason: item.reason,
        });
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;
    const HOUR: i64 = 3_600_000;

    fn post(id: &str, author: &str, hours_ago: i64, likes: i64) -> Candidate {
        Candidate {
            post_id: id.into(),
            author_id: author.into(),
            created_at: NOW - hours_ago * HOUR,
            likes,
            reposts: 0,
            replies: 0,
            has_media: false,
            hashtags: Vec::new(),
            in_network: true,
            liked_by_following: 0,
            liked_by: None,
        }
    }

    fn ids(ranked: &[Ranked]) -> Vec<&str> {
        ranked.iter().map(|r| r.post_id.as_str()).collect()
    }

    #[test]
    fn engagement_counts_but_freshness_wins_over_time() {
        let none = Interests::default();
        let (fresh, _) = score(&post("a", "x", 1, 10), &none, NOW);
        let (old_viral, _) = score(&post("b", "x", 72, 500), &none, NOW);
        let (fresh_quiet, _) = score(&post("c", "x", 1, 0), &none, NOW);
        assert!(fresh > fresh_quiet);
        assert!(fresh > old_viral, "{fresh} vs {old_viral}");
    }

    #[test]
    fn interests_and_social_proof_raise_scores_and_explain_them() {
        let interests = Interests {
            authors: HashMap::from([("fav".into(), 1.0)]),
            tags: HashMap::from([("rust".into(), 0.9)]),
        };
        let base = score(&post("a", "other", 2, 5), &interests, NOW).0;
        assert!(score(&post("a", "fav", 2, 5), &interests, NOW).0 > base);

        let mut topical = post("t", "other", 2, 5);
        topical.in_network = false;
        topical.hashtags = vec!["rust".into()];
        let (topical_score, reason) = score(&topical, &interests, NOW);
        assert_eq!(reason, Some(Reason::Topic("rust".into())));

        let mut liked = topical.clone();
        liked.liked_by_following = 3;
        liked.liked_by = Some("bob".into());
        let (liked_score, reason) = score(&liked, &interests, NOW);
        assert!(liked_score > topical_score);
        assert_eq!(reason, Some(Reason::LikedBy("bob".into())));

        let mut plain = post("p", "other", 2, 5);
        plain.in_network = false;
        assert_eq!(
            score(&plain, &Interests::default(), NOW).1,
            Some(Reason::Popular)
        );
        assert_eq!(score(&post("f", "other", 2, 5), &interests, NOW).1, None);
    }

    #[test]
    fn one_author_cannot_fill_the_feed() {
        // "loud" has the five best posts; others are a little worse.
        let mut candidates: Vec<Candidate> = (0..5)
            .map(|n| post(&format!("loud{n}"), "loud", 1, 100))
            .collect();
        candidates.extend((0..10).map(|n| post(&format!("q{n}"), &format!("quiet{n}"), 1, 5)));
        let ranked = rank(candidates, &Interests::default(), NOW, 10);
        assert_eq!(ranked.len(), 10);
        // loud's best post still leads; later ones are spaced out.
        assert_eq!(ranked[0].author_id, "loud");
        // Never twice in a row, and spread out rather than front-loaded.
        for pair in ranked.windows(2) {
            assert_ne!(pair[0].author_id, pair[1].author_id, "{:?}", ids(&ranked));
        }
        let loud = ranked.iter().filter(|r| r.author_id == "loud").count();
        assert!((2..=4).contains(&loud), "{:?}", ids(&ranked));
    }

    #[test]
    fn recommendations_come_in_short_runs() {
        let mut candidates: Vec<Candidate> = (0..8)
            .map(|n| {
                let mut c = post(&format!("rec{n}"), &format!("stranger{n}"), 1, 1_000);
                c.in_network = false;
                c
            })
            .collect();
        candidates.extend((0..2).map(|n| post(&format!("f{n}"), &format!("friend{n}"), 5, 1)));
        let ranked = rank(candidates, &Interests::default(), NOW, 10);
        let pattern: String = ranked
            .iter()
            .map(|r| if r.reason.is_none() { 'F' } else { 'r' })
            .collect();
        assert_eq!(pattern, "rrrFrrrFrr");
    }

    #[test]
    fn duplicates_merge_and_the_order_is_deterministic() {
        let mut liked = post("same", "a", 1, 3);
        liked.in_network = false;
        liked.liked_by_following = 2;
        liked.liked_by = Some("bob".into());
        let followed = post("same", "a", 1, 3);
        let ranked = rank(
            vec![liked, followed, post("other", "b", 1, 3)],
            &Interests::default(),
            NOW,
            10,
        );
        assert_eq!(ranked.len(), 2);
        let merged = ranked.iter().find(|r| r.post_id == "same").expect("merged");
        // In network (no reason), but the social proof still counted.
        assert_eq!(merged.reason, None);
        assert_eq!(ids(&ranked), ["same", "other"]);
        assert!(rank(Vec::new(), &Interests::default(), NOW, 10).is_empty());
    }
}
