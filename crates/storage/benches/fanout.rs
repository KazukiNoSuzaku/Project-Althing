//! Fan-out on read vs fan-out on write, on a power-law follow graph.
//!
//! Althing builds the Following timeline at read time: a bounded merge of
//! the newest posts of every account you follow (`Timeline::Following`).
//! The alternative is to copy each new post into every follower's
//! materialized `home_timeline` when it's written, so a read is one index
//! range scan. This bench measures both sides of that trade:
//!
//! * `read/*` — one 20-post page for a typical viewer (follows ~30) and a
//!   heavy one (follows 1,000).
//! * `write/*` — publishing one post as a typical author and as the
//!   celebrity everyone follows.
//!
//! Run with `cargo bench -p althing-storage --bench fanout`.

use std::time::Duration;

use althing_domain::ids::ulid_floor;
use althing_storage::{
    Db, DbConfig,
    bulk::SqlValue,
    posts::{PostRecord, Timeline},
};
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use tokio::runtime::Runtime;

const USERS: usize = 3_000;
const POSTS_PER_USER: usize = 10;
const PAGE: u32 = 20;
/// Follows the 1,000 most-followed accounts.
const HEAVY: usize = 1;
/// Follows a typical ~30.
const TYPICAL: usize = 2;
/// Followed by everyone.
const CELEBRITY: usize = 0;

/// xorshift64*: deterministic, so every run benches the same graph.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in `[0, 1)`.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    db: Db,
    users: Vec<String>,
    /// How many followers each user has.
    follower_counts: Vec<usize>,
}

fn user_id(i: usize) -> String {
    ulid_floor(1_600_000_000_000 + i as i64)
}

async fn build() -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let (db, writer) = Db::open(&DbConfig {
        path: dir.path().join("bench.db"),
        read_pool_size: 4,
    })
    .await
    .expect("open db");
    // The writer actor runs for the life of the process.
    std::mem::forget(writer);

    let users: Vec<String> = (0..USERS).map(user_id).collect();
    let rows = users
        .iter()
        .enumerate()
        .map(|(i, id)| {
            vec![
                SqlValue::from(id.as_str()),
                format!("user{i}").into(),
                format!("user{i}@bench.test").into(),
                "x".into(),
                format!("User {i}").into(),
                0i64.into(),
                0i64.into(),
            ]
        })
        .collect();
    db.bulk_insert(
        "users",
        &[
            "id",
            "username",
            "email",
            "password_hash",
            "display_name",
            "created_at",
            "updated_at",
        ],
        rows,
    )
    .await
    .expect("users");

    // Power-law graph: out-degree is Pareto (min 10, α = 1.6, capped), and
    // targets are drawn with a cubic skew toward low ids, so a few accounts
    // collect most of the followers, as on real networks.
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut follows = Vec::new();
    let mut follower_counts = vec![0; USERS];
    let mut follow_counts = vec![0; USERS];
    for follower in 0..USERS {
        let mut targets = std::collections::BTreeSet::new();
        if follower != CELEBRITY {
            targets.insert(CELEBRITY);
        }
        let degree = match follower {
            HEAVY => 1_000,
            TYPICAL => 30,
            _ => ((10.0 / (1.0 - rng.unit()).powf(1.0 / 1.6)) as usize).min(800),
        };
        if follower == HEAVY {
            targets.extend((0..USERS).filter(|&t| t != HEAVY).take(degree));
        }
        while targets.len() < degree {
            let target = (USERS as f64 * rng.unit().powi(3)) as usize;
            if target != follower {
                targets.insert(target);
            }
        }
        for target in targets {
            follower_counts[target] += 1;
            follow_counts[follower] += 1;
            follows.push(vec![
                SqlValue::from(users[follower].as_str()),
                users[target].as_str().into(),
                0i64.into(),
            ]);
        }
    }
    for chunk in follows.chunks(50_000) {
        db.bulk_insert(
            "follows",
            &["follower_id", "followee_id", "created_at"],
            chunk.to_vec(),
        )
        .await
        .expect("follows");
    }

    // Posts spread over the last few days, interleaved across authors.
    let start = 1_700_000_000_000i64;
    let mut posts = Vec::new();
    for round in 0..POSTS_PER_USER {
        for (i, author) in users.iter().enumerate() {
            let ms = start + ((round * USERS + i) as i64) * 7_000;
            let id = ulid_floor(ms);
            posts.push(vec![
                SqlValue::from(id.as_str()),
                author.as_str().into(),
                format!("post {round} by {i}").into(),
                id.as_str().into(),
                ms.into(),
            ]);
        }
    }
    for chunk in posts.chunks(50_000) {
        db.bulk_insert(
            "posts",
            &["id", "author_id", "body", "root_id", "created_at"],
            chunk.to_vec(),
        )
        .await
        .expect("posts");
    }

    // The materialized alternative: one row per (follower, post).
    db.execute_on_writer(
        "CREATE TABLE home_timeline (user_id TEXT NOT NULL, post_id TEXT NOT NULL, \
         PRIMARY KEY (user_id, post_id)) STRICT, WITHOUT ROWID",
    )
    .await
    .expect("home_timeline");
    db.execute_on_writer(
        "INSERT INTO home_timeline (user_id, post_id) \
         SELECT f.follower_id, p.id FROM follows f JOIN posts p ON p.author_id = f.followee_id \
         UNION ALL SELECT author_id, id FROM posts",
    )
    .await
    .expect("fill home_timeline");
    db.execute_on_writer("ANALYZE").await.expect("analyze");

    let rows = db
        .count("SELECT COUNT(*) FROM home_timeline")
        .await
        .expect("count");
    let edges = follows.len();
    eprintln!(
        "fixture: {USERS} users, {edges} follows, {} posts, {rows} home_timeline rows; \
         celebrity has {} followers, typical viewer follows {}, heavy follows {}",
        USERS * POSTS_PER_USER,
        follower_counts[CELEBRITY],
        follow_counts[TYPICAL],
        follow_counts[HEAVY],
    );

    Fixture {
        _dir: dir,
        db,
        users,
        follower_counts,
    }
}

/// A page read from the materialized timeline: one range scan, then the
/// same batch load the real timeline does.
async fn materialized_page(db: &Db, viewer: &str) -> Vec<PostRecord> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT post_id FROM home_timeline WHERE user_id = ? ORDER BY post_id DESC LIMIT ?",
    )
    .bind(viewer)
    .bind(PAGE)
    .fetch_all(db.read())
    .await
    .expect("keys");
    db.posts().get_many(viewer, &ids).await.expect("posts")
}

/// Writes one post; with `fan_out`, also copies it to every follower.
async fn publish(db: &Db, author: &str, fan_out: bool, ms: i64) {
    let author = author.to_owned();
    db.writer()
        .transaction(move |conn| {
            Box::pin(async move {
                let id = ulid_floor(ms);
                sqlx::query(
                    "INSERT INTO posts (id, author_id, body, root_id, created_at) \
                     VALUES (?1, ?2, 'bench', ?1, ?3)",
                )
                .bind(&id)
                .bind(&author)
                .bind(ms)
                .execute(&mut *conn)
                .await?;
                if fan_out {
                    sqlx::query(
                        "INSERT INTO home_timeline (user_id, post_id) \
                         SELECT follower_id, ?1 FROM follows WHERE followee_id = ?2 \
                         UNION ALL SELECT ?2, ?1",
                    )
                    .bind(&id)
                    .bind(&author)
                    .execute(&mut *conn)
                    .await?;
                }
                Ok(())
            })
        })
        .await
        .expect("publish");
}

fn fanout(c: &mut Criterion) {
    let rt = Runtime::new().expect("runtime");
    let fixture = rt.block_on(build());
    let db = &fixture.db;

    let mut read = c.benchmark_group("read");
    read.measurement_time(Duration::from_secs(5));
    for (name, viewer) in [("typical", TYPICAL), ("heavy", HEAVY)] {
        let viewer = fixture.users[viewer].as_str();
        // Sanity: both strategies return the same page.
        let (on_read, on_write) = rt.block_on(async {
            let page = db
                .posts()
                .timeline(viewer, Timeline::Following, None, PAGE)
                .await
                .expect("timeline");
            let on_read: Vec<String> = page.entries.iter().map(|e| e.post.id.clone()).collect();
            let mut on_write: Vec<String> = materialized_page(db, viewer)
                .await
                .into_iter()
                .map(|p| p.id)
                .collect();
            on_write.sort_unstable_by(|a, b| b.cmp(a));
            (on_read, on_write)
        });
        assert_eq!(on_read, on_write, "{name}: strategies disagree");

        read.bench_function(BenchmarkId::new("fan_out_on_read", name), |b| {
            b.iter(|| {
                rt.block_on(db.posts().timeline(viewer, Timeline::Following, None, PAGE))
                    .expect("timeline")
            });
        });
        read.bench_function(BenchmarkId::new("fan_out_on_write", name), |b| {
            b.iter(|| rt.block_on(materialized_page(db, viewer)));
        });
    }
    read.finish();

    let mut write = c.benchmark_group("write");
    write.measurement_time(Duration::from_secs(5));
    // A typical author: the median follower count among non-celebrities.
    let mut counts: Vec<(usize, usize)> = fixture
        .follower_counts
        .iter()
        .copied()
        .enumerate()
        .filter(|&(i, _)| i != CELEBRITY)
        .collect();
    counts.sort_unstable_by_key(|&(_, n)| n);
    let (median_author, median_followers) = counts[counts.len() / 2];
    eprintln!(
        "typical author has {median_followers} followers; celebrity has {}",
        fixture.follower_counts[CELEBRITY]
    );
    let mut clock = 1_800_000_000_000i64;
    for (name, author) in [("typical", median_author), ("celebrity", CELEBRITY)] {
        let author = fixture.users[author].as_str();
        for (strategy, fan_out) in [("fan_out_on_read", false), ("fan_out_on_write", true)] {
            write.bench_function(BenchmarkId::new(strategy, name), |b| {
                b.iter(|| {
                    clock += 1;
                    rt.block_on(publish(db, author, fan_out, clock));
                });
            });
        }
    }
    write.finish();
}

criterion_group!(benches, fanout);
criterion_main!(benches);
