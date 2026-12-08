//! Analytics for Althing, on DuckDB.
//!
//! SQLite is built for many small transactions; questions like "which
//! hashtags are suddenly popular" or "whom do your follows follow" scan and
//! aggregate whole tables, which is what a columnar engine is for. So the
//! analytics side works on a periodic snapshot:
//!
//! 1. [`Analytics::begin_snapshot`] opens a staging area. The caller streams
//!    rows from SQLite into it in pages (DuckDB's appender, no SQL parsing
//!    per row), so SQLite never holds a long read open.
//! 2. [`Staging::finish`] derives per-user counts, swaps the staged tables in
//!    atomically (queries never see half a snapshot), and writes them to
//!    Parquet files beside a `snapshot.json` manifest.
//! 3. On startup, [`Analytics::open`] loads the last Parquet snapshot, so
//!    trends and suggestions are available before the first new snapshot.
//!
//! The Parquet files are also the "export": any tool that reads Parquet
//! (DuckDB's CLI, pandas, Polars, Spark) can open them.
//!
//! Results are a few minutes stale by design. The API filters them against
//! live data (blocks, follows made since) before showing them.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use duckdb::{Connection, params};
use serde::{Deserialize, Serialize};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// A hashtag needs this many uses in the last day to trend.
pub const MIN_DAILY_USES: i64 = 3;

/// ...and to be this many standard deviations above its usual day.
pub const MIN_SCORE: f64 = 2.0;

/// The tables a snapshot consists of, and their columns.
const TABLES: [(&str, &str); 4] = [
    (
        "posts",
        "id VARCHAR NOT NULL, author_id VARCHAR NOT NULL, created_at BIGINT NOT NULL, is_reply BOOLEAN NOT NULL",
    ),
    (
        "hashtag_uses",
        "tag VARCHAR NOT NULL, post_id VARCHAR NOT NULL, created_at BIGINT NOT NULL",
    ),
    (
        "follows",
        "follower_id VARCHAR NOT NULL, followee_id VARCHAR NOT NULL",
    ),
    (
        "likes",
        "user_id VARCHAR NOT NULL, post_id VARCHAR NOT NULL, created_at BIGINT NOT NULL",
    ),
];

/// How far back likes and posts count towards someone's interests.
pub const INTEREST_WINDOW_MS: i64 = 30 * DAY_MS;

/// Tables derived from the snapshot (not exported).
const DERIVED: &str = "
    CREATE OR REPLACE TABLE follower_counts AS
        SELECT followee_id AS user_id, count(*) AS n FROM follows GROUP BY ALL;
    CREATE OR REPLACE TABLE following_counts AS
        SELECT follower_id AS user_id, count(*) AS n FROM follows GROUP BY ALL;
";

#[derive(Debug, thiserror::Error)]
pub enum AnalyticsError {
    #[error(transparent)]
    DuckDb(#[from] duckdb::Error),
    #[error("analytics I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("analytics manifest: {0}")]
    Manifest(#[from] serde_json::Error),
    #[error("the analytics connection lock was poisoned")]
    Poisoned,
}

/// What a snapshot holds, as written to `snapshot.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotInfo {
    /// When the rows were read (ms since the Unix epoch).
    pub taken_at: i64,
    pub posts: u64,
    pub hashtag_uses: u64,
    pub follows: u64,
    /// Likes of the last [`INTEREST_WINDOW_MS`].
    #[serde(default)]
    pub likes: u64,
}

/// A hashtag that's more popular today than usual.
#[derive(Debug, Clone, PartialEq)]
pub struct Trend {
    pub tag: String,
    /// Posts in the last 24 hours.
    pub day: i64,
    /// Posts in the 7 days before that.
    pub week: i64,
    /// Distinct authors in the last 24 hours.
    pub authors: i64,
    /// How far above its usual daily volume the tag is, in standard
    /// deviations of a Poisson count (higher is more surprising).
    pub score: f64,
}

impl Trend {
    /// Whether it's trending (well above its usual volume) rather than
    /// only filling the list as a popular tag of the week.
    #[must_use]
    pub fn rising(&self) -> bool {
        self.day >= MIN_DAILY_USES && self.authors >= 2 && self.score >= MIN_SCORE
    }
}

/// Someone a user might want to follow.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub user_id: String,
    /// Weighted count of the user's follows who follow them.
    pub score: f64,
    /// How many of the user's follows follow them (0: suggested for being popular).
    pub mutuals: i64,
    /// The most telling of those follows, for "Followed by …".
    pub via: Option<String>,
}

pub struct PostRow {
    pub id: String,
    pub author_id: String,
    pub created_at: i64,
    pub is_reply: bool,
}

pub struct HashtagUse {
    pub tag: String,
    pub post_id: String,
    pub created_at: i64,
}

pub struct FollowRow {
    pub follower_id: String,
    pub followee_id: String,
}

pub struct LikeRow {
    pub user_id: String,
    pub post_id: String,
    pub created_at: i64,
}

/// What someone engages with: authors and hashtags, each weighted from 0
/// to 1 (relative to their strongest interest).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InterestProfile {
    pub authors: Vec<(String, f64)>,
    pub tags: Vec<(String, f64)>,
}

/// Scales weights so the largest is 1.
fn normalized(mut weights: Vec<(String, f64)>) -> Vec<(String, f64)> {
    let max = weights.iter().map(|(_, w)| *w).fold(0.0_f64, f64::max);
    if max > 0.0 {
        for (_, weight) in &mut weights {
            *weight /= max;
        }
    }
    weights
}

/// The analytics database: in memory, persisted as Parquet snapshots.
pub struct Analytics {
    conn: Mutex<Connection>,
    dir: PathBuf,
    info: Mutex<Option<SnapshotInfo>>,
}

impl std::fmt::Debug for Analytics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Analytics").field("dir", &self.dir).finish()
    }
}

/// Quotes a path as an SQL string literal.
fn literal(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "''"))
}

impl Analytics {
    /// Opens the analytics database, loading the snapshot in `dir` if there
    /// is a readable one (otherwise it starts empty).
    pub fn open(dir: &Path) -> Result<Self, AnalyticsError> {
        std::fs::create_dir_all(dir)?;
        let conn = Connection::open_in_memory()?;
        for (table, columns) in TABLES {
            conn.execute_batch(&format!("CREATE TABLE {table} ({columns});"))?;
        }
        conn.execute_batch(DERIVED)?;
        let analytics = Self {
            conn: Mutex::new(conn),
            dir: dir.to_owned(),
            info: Mutex::new(None),
        };
        match analytics.load() {
            Ok(info) => {
                *analytics
                    .info
                    .lock()
                    .map_err(|_| AnalyticsError::Poisoned)? = info
            }
            Err(error) => tracing::warn!(%error, "ignoring unreadable analytics snapshot"),
        }
        Ok(analytics)
    }

    /// Loads the Parquet snapshot named by `snapshot.json`, if present.
    fn load(&self) -> Result<Option<SnapshotInfo>, AnalyticsError> {
        let manifest = self.dir.join("snapshot.json");
        if !manifest.exists() {
            return Ok(None);
        }
        let info: SnapshotInfo = serde_json::from_slice(&std::fs::read(manifest)?)?;
        let conn = self.conn()?;
        let mut sql = String::from("BEGIN;");
        for (table, columns) in TABLES {
            let path = self.dir.join(format!("{table}.parquet"));
            sql.push_str(&format!("CREATE OR REPLACE TABLE {table} ({columns});"));
            // A snapshot from an older version may lack a newer table: it
            // stays empty until the next snapshot.
            if path.exists() {
                sql.push_str(&format!(
                    "INSERT INTO {table} SELECT * FROM read_parquet({});",
                    literal(&path)
                ));
            }
        }
        sql.push_str(DERIVED);
        sql.push_str("COMMIT;");
        if let Err(error) = conn.execute_batch(&sql) {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(error.into());
        }
        Ok(Some(info))
    }

    fn conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, AnalyticsError> {
        self.conn.lock().map_err(|_| AnalyticsError::Poisoned)
    }

    /// The snapshot queries currently run against (`None`: no data yet).
    #[must_use]
    pub fn info(&self) -> Option<SnapshotInfo> {
        self.info.lock().ok().and_then(|info| info.clone())
    }

    /// Starts a new snapshot. Queries keep using the current one meanwhile.
    /// The staging area is `Send`, so it can move between blocking tasks.
    pub fn begin_snapshot(self: &Arc<Self>) -> Result<Staging, AnalyticsError> {
        // Its own connection to the same database, so loading doesn't hold
        // the lock queries need.
        let conn = self.conn()?.try_clone()?;
        for (table, columns) in TABLES {
            conn.execute_batch(&format!(
                "CREATE OR REPLACE TABLE stage_{table} ({columns});"
            ))?;
        }
        Ok(Staging {
            analytics: Arc::clone(self),
            conn,
            counts: SnapshotInfo {
                taken_at: 0,
                posts: 0,
                hashtag_uses: 0,
                follows: 0,
                likes: 0,
            },
        })
    }

    /// Hashtags used unusually often in the 24 hours before `now`, compared
    /// with their average day over the week before. A tag needs
    /// [`MIN_DAILY_USES`] posts from at least two people to trend, so one
    /// person can't make a trend alone. When too few tags trend (a quiet
    /// day), the most used tags of the week fill the list.
    pub fn trending(&self, now: i64, limit: usize) -> Result<Vec<Trend>, AnalyticsError> {
        let conn = self.conn()?;
        let mut statement = conn.prepare(
            "WITH uses AS (
                 SELECT u.tag, u.created_at, p.author_id
                 FROM hashtag_uses u JOIN posts p ON p.id = u.post_id
                 WHERE u.created_at >= ?1 - 8 * ?2 AND u.created_at <= ?1
             ), counted AS (
                 SELECT tag,
                        count(*) FILTER (WHERE created_at >= ?1 - ?2) AS day,
                        count(*) FILTER (WHERE created_at < ?1 - ?2) AS week,
                        count(DISTINCT author_id) FILTER (WHERE created_at >= ?1 - ?2) AS authors
                 FROM uses GROUP BY tag
             )
             SELECT tag, day, week, authors,
                    (day - week / 7.0) / sqrt(week / 7.0 + 1) AS score,
                    day >= ?3 AND authors >= 2 AND (day - week / 7.0) / sqrt(week / 7.0 + 1) >= ?5 AS trending
             FROM counted
             WHERE day > 0 OR week >= 2
             ORDER BY trending DESC,
                      CASE WHEN trending THEN score END DESC,
                      day + week DESC, tag
             LIMIT ?4",
        )?;
        let rows = statement.query_map(
            params![now, DAY_MS, MIN_DAILY_USES, limit as i64, MIN_SCORE],
            |row| {
                Ok(Trend {
                    tag: row.get(0)?,
                    day: row.get(1)?,
                    week: row.get(2)?,
                    authors: row.get(3)?,
                    score: row.get(4)?,
                })
            },
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// What `user` engaged with in the [`INTEREST_WINDOW_MS`] before `now`:
    ///
    /// * **authors**: whose posts they liked, by how many likes;
    /// * **tags**: hashtags on posts they liked (1 each) or wrote (2 each).
    ///
    /// The strongest few of each, weighted relative to the strongest.
    pub fn interests(&self, user: &str, now: i64) -> Result<InterestProfile, AnalyticsError> {
        let since = now - INTEREST_WINDOW_MS;
        let conn = self.conn()?;
        let mut authors = conn.prepare(
            "SELECT p.author_id, count(*)::DOUBLE AS n
             FROM likes l JOIN posts p ON p.id = l.post_id
             WHERE l.user_id = ?1 AND l.created_at >= ?2 AND p.author_id <> ?1
             GROUP BY p.author_id ORDER BY n DESC, p.author_id LIMIT 50",
        )?;
        let authors = authors
            .query_map(params![user, since], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<(String, f64)>, _>>()?;
        let mut tags = conn.prepare(
            "SELECT tag, sum(weight) AS w FROM (
                 SELECT u.tag, 1.0 AS weight
                 FROM likes l JOIN hashtag_uses u ON u.post_id = l.post_id
                 WHERE l.user_id = ?1 AND l.created_at >= ?2
                 UNION ALL
                 SELECT u.tag, 2.0 AS weight
                 FROM posts p JOIN hashtag_uses u ON u.post_id = p.id
                 WHERE p.author_id = ?1 AND p.created_at >= ?2
             ) GROUP BY tag ORDER BY w DESC, tag LIMIT 10",
        )?;
        let tags = tags
            .query_map(params![user, since], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<(String, f64)>, _>>()?;
        Ok(InterestProfile {
            authors: normalized(authors),
            tags: normalized(tags),
        })
    }

    /// Accounts followed by the accounts `user` follows ("friends of
    /// friends"), scored like Adamic–Adar: each mutual counts
    /// `1 / ln(2 + how many they follow)`, so a follow from someone selective
    /// says more than one from someone who follows everyone. If that finds
    /// fewer than `limit` (a new account follows nobody), the most followed
    /// accounts fill the list. Includes accounts the caller must still
    /// filter out (blocked, followed since the snapshot).
    pub fn suggested_accounts(
        &self,
        user: &str,
        limit: usize,
    ) -> Result<Vec<Suggestion>, AnalyticsError> {
        let conn = self.conn()?;
        let mut statement = conn.prepare(
            "WITH mine AS (
                 SELECT followee_id AS friend FROM follows WHERE follower_id = ?1
             ), paths AS (
                 SELECT f.followee_id AS candidate, f.follower_id AS friend,
                        1.0 / ln(2 + coalesce(c.n, 0)) AS weight
                 FROM follows f
                 JOIN mine m ON m.friend = f.follower_id
                 LEFT JOIN following_counts c ON c.user_id = f.follower_id
                 WHERE f.followee_id <> ?1
                   AND f.followee_id NOT IN (SELECT friend FROM mine)
             ), scored AS (
                 SELECT candidate, sum(weight) AS score, count(*) AS mutuals,
                        arg_max(friend, weight) AS via
                 FROM paths GROUP BY candidate
             ), popular AS (
                 SELECT user_id AS candidate, 0.0 AS score, 0 AS mutuals, NULL AS via, n
                 FROM follower_counts
                 WHERE user_id <> ?1
                   AND user_id NOT IN (SELECT friend FROM mine)
                   AND user_id NOT IN (SELECT candidate FROM scored)
                 ORDER BY n DESC LIMIT ?2
             )
             SELECT candidate, score, mutuals, via FROM (
                 SELECT candidate, score, mutuals, via, 0 AS tier, 0 AS n FROM scored
                 UNION ALL
                 SELECT candidate, score, mutuals, via, 1 AS tier, n FROM popular
             )
             ORDER BY tier, score DESC, n DESC, mutuals DESC, candidate
             LIMIT ?2",
        )?;
        let rows = statement.query_map(params![user, limit as i64], |row| {
            Ok(Suggestion {
                user_id: row.get(0)?,
                score: row.get(1)?,
                mutuals: row.get(2)?,
                via: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

/// A snapshot being loaded. Dropping it without [`Staging::finish`] leaves
/// the current snapshot in place.
pub struct Staging {
    analytics: Arc<Analytics>,
    conn: Connection,
    counts: SnapshotInfo,
}

impl Staging {
    pub fn append_posts(&mut self, rows: &[PostRow]) -> Result<(), AnalyticsError> {
        let mut appender = self.conn.appender("stage_posts")?;
        for row in rows {
            appender.append_row(params![row.id, row.author_id, row.created_at, row.is_reply])?;
        }
        appender.flush()?;
        self.counts.posts += rows.len() as u64;
        Ok(())
    }

    pub fn append_hashtag_uses(&mut self, rows: &[HashtagUse]) -> Result<(), AnalyticsError> {
        let mut appender = self.conn.appender("stage_hashtag_uses")?;
        for row in rows {
            appender.append_row(params![row.tag, row.post_id, row.created_at])?;
        }
        appender.flush()?;
        self.counts.hashtag_uses += rows.len() as u64;
        Ok(())
    }

    pub fn append_likes(&mut self, rows: &[LikeRow]) -> Result<(), AnalyticsError> {
        let mut appender = self.conn.appender("stage_likes")?;
        for row in rows {
            appender.append_row(params![row.user_id, row.post_id, row.created_at])?;
        }
        appender.flush()?;
        self.counts.likes += rows.len() as u64;
        Ok(())
    }

    pub fn append_follows(&mut self, rows: &[FollowRow]) -> Result<(), AnalyticsError> {
        let mut appender = self.conn.appender("stage_follows")?;
        for row in rows {
            appender.append_row(params![row.follower_id, row.followee_id])?;
        }
        appender.flush()?;
        self.counts.follows += rows.len() as u64;
        Ok(())
    }

    /// Swaps the staged tables in and writes the snapshot to disk.
    /// `taken_at` is when reading from the database started.
    pub fn finish(mut self, taken_at: i64) -> Result<SnapshotInfo, AnalyticsError> {
        self.counts.taken_at = taken_at;
        let mut swap = String::from("BEGIN;");
        for (table, _) in TABLES {
            swap.push_str(&format!(
                "DROP TABLE {table}; ALTER TABLE stage_{table} RENAME TO {table};"
            ));
        }
        swap.push_str(DERIVED);
        swap.push_str("COMMIT;");
        {
            // Held for the swap only: queries wait a moment, never see a mix.
            let conn = self.analytics.conn()?;
            if let Err(error) = conn.execute_batch(&swap) {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(error.into());
            }
        }
        *self
            .analytics
            .info
            .lock()
            .map_err(|_| AnalyticsError::Poisoned)? = Some(self.counts.clone());

        // Export: each file is written beside its final name and renamed
        // over it, then the manifest last, so a crash leaves the previous
        // snapshot readable. (Files of different snapshots can mix after a
        // crash mid-export; that's harmless for derived statistics.)
        let dir = &self.analytics.dir;
        for (table, _) in TABLES {
            let tmp = dir.join(format!("{table}.parquet.tmp"));
            self.conn.execute_batch(&format!(
                "COPY {table} TO {} (FORMAT parquet, COMPRESSION zstd);",
                literal(&tmp)
            ))?;
            std::fs::rename(&tmp, dir.join(format!("{table}.parquet")))?;
        }
        let manifest = dir.join("snapshot.json.tmp");
        std::fs::write(&manifest, serde_json::to_vec_pretty(&self.counts)?)?;
        std::fs::rename(manifest, dir.join("snapshot.json"))?;
        Ok(self.counts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;
    const HOUR: i64 = 60 * 60 * 1000;

    struct Data {
        posts: Vec<PostRow>,
        uses: Vec<HashtagUse>,
        follows: Vec<FollowRow>,
        likes: Vec<LikeRow>,
    }

    impl Data {
        fn new() -> Self {
            Self {
                posts: Vec::new(),
                uses: Vec::new(),
                follows: Vec::new(),
                likes: Vec::new(),
            }
        }

        fn like(&mut self, user: &str, post_index: usize) {
            let post = &self.posts[post_index];
            self.likes.push(LikeRow {
                user_id: user.into(),
                post_id: post.id.clone(),
                created_at: post.created_at + 1,
            });
        }

        fn post(&mut self, author: &str, tag: &str, hours_ago: i64) {
            let id = format!("p{}", self.posts.len());
            let created_at = NOW - hours_ago * HOUR;
            self.uses.push(HashtagUse {
                tag: tag.into(),
                post_id: id.clone(),
                created_at,
            });
            self.posts.push(PostRow {
                id,
                author_id: author.into(),
                created_at,
                is_reply: false,
            });
        }

        fn follow(&mut self, follower: &str, followee: &str) {
            self.follows.push(FollowRow {
                follower_id: follower.into(),
                followee_id: followee.into(),
            });
        }

        fn load(&self, analytics: &Arc<Analytics>) -> SnapshotInfo {
            let mut staging = analytics.begin_snapshot().expect("begin");
            staging.append_posts(&self.posts).expect("posts");
            staging.append_hashtag_uses(&self.uses).expect("uses");
            staging.append_follows(&self.follows).expect("follows");
            staging.append_likes(&self.likes).expect("likes");
            staging.finish(NOW).expect("finish")
        }
    }

    #[test]
    fn trends_are_spikes_not_just_volume() {
        let dir = tempfile::tempdir().expect("tempdir");
        let analytics = Arc::new(Analytics::open(dir.path()).expect("open"));
        assert!(analytics.trending(NOW, 5).expect("trending").is_empty());

        let mut data = Data::new();
        // #coffee: steady, 4 a day all week and today. Popular, not trending.
        for day in 0..8 {
            for n in 0..4 {
                data.post(&format!("c{n}"), "coffee", day * 24 + 2);
            }
        }
        // #eclipse: nothing all week, 6 posts from 3 people today.
        for n in 0..6 {
            data.post(&format!("e{}", n % 3), "eclipse", 1 + n);
        }
        // #me: one person, many posts today. Not a trend.
        for n in 0..10 {
            data.post("solo", "me", n);
        }
        data.load(&analytics);

        let trends = analytics.trending(NOW, 5).expect("trending");
        let tags: Vec<&str> = trends.iter().map(|t| t.tag.as_str()).collect();
        assert_eq!(tags, ["eclipse", "coffee", "me"]);
        assert_eq!(
            (trends[0].day, trends[0].week, trends[0].authors),
            (6, 0, 3)
        );
        assert!(trends[0].score > 5.0);
    }

    #[test]
    fn suggests_friends_of_friends_then_popular_accounts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let analytics = Arc::new(Analytics::open(dir.path()).expect("open"));
        let mut data = Data::new();
        // me → a, b. a → x, y. b → x. hub follows everyone (a weak signal).
        data.follow("me", "a");
        data.follow("me", "b");
        data.follow("a", "x");
        data.follow("a", "y");
        data.follow("b", "x");
        data.follow("b", "me");
        for n in 0..20 {
            data.follow(&format!("fan{n}"), "star");
        }
        data.load(&analytics);

        let suggestions = analytics.suggested_accounts("me", 3).expect("suggest");
        let ids: Vec<&str> = suggestions.iter().map(|s| s.user_id.as_str()).collect();
        // x (two mutuals) before y (one), then the most followed account.
        assert_eq!(ids, ["x", "y", "star"]);
        assert_eq!(suggestions[0].mutuals, 2);
        assert_eq!(suggestions[1].via.as_deref(), Some("a"));
        assert_eq!(
            (suggestions[2].mutuals, suggestions[2].via.as_deref()),
            (0, None)
        );

        // Nobody followed yet: popular accounts only.
        let fresh = analytics.suggested_accounts("new", 1).expect("suggest");
        assert_eq!(fresh[0].user_id, "star");
    }

    #[test]
    fn interests_come_from_likes_and_own_posts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let analytics = Arc::new(Analytics::open(dir.path()).expect("open"));
        let mut data = Data::new();
        data.post("ada", "rust", 2); // 0
        data.post("ada", "rust", 3); // 1
        data.post("bob", "coffee", 4); // 2
        data.post("me", "design", 5); // 3: my own post
        data.like("me", 0);
        data.like("me", 1);
        data.like("me", 2);
        data.like("someone", 2);
        data.load(&analytics);

        let profile = analytics.interests("me", NOW).expect("interests");
        assert_eq!(
            profile.authors,
            [("ada".to_owned(), 1.0), ("bob".to_owned(), 0.5)]
        );
        // rust 2 likes, design 2 (own post), coffee 1.
        assert_eq!(
            profile.tags,
            [
                ("design".to_owned(), 1.0),
                ("rust".to_owned(), 1.0),
                ("coffee".to_owned(), 0.5)
            ]
        );
        assert_eq!(
            analytics.interests("nobody", NOW).expect("interests"),
            InterestProfile::default()
        );
    }

    #[test]
    fn snapshots_survive_a_restart() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut data = Data::new();
        for n in 0..3 {
            data.post(&format!("u{n}"), "rust", n);
        }
        data.follow("u0", "u1");
        let info = {
            let analytics = Arc::new(Analytics::open(dir.path()).expect("open"));
            data.load(&analytics)
        };
        assert_eq!((info.posts, info.hashtag_uses, info.follows), (3, 3, 1));
        assert!(dir.path().join("posts.parquet").exists());

        let reopened = Analytics::open(dir.path()).expect("reopen");
        assert_eq!(reopened.info(), Some(info));
        assert_eq!(reopened.trending(NOW, 5).expect("trending")[0].tag, "rust");
        assert_eq!(
            reopened.suggested_accounts("nobody", 1).expect("suggest")[0].user_id,
            "u1"
        );
    }
}
