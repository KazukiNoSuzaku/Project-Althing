//! Fills an empty Althing database with a large, realistic dataset.
//!
//! ```text
//! cargo run --release -p althing-seed -- --data-dir data            # 50k users, 1M posts
//! cargo run --release -p althing-seed -- --data-dir data --users 5000 --posts 100000
//! ```
//!
//! What "realistic" means here:
//! * **Follower counts follow a power law.** Each follow picks its target by
//!   a Zipf distribution over a popularity ranking, so a few accounts have
//!   thousands of followers and most have a handful.
//! * **Activity is skewed too.** Popular accounts post more, and how many
//!   likes a post gets grows with its author's audience, with a long tail.
//! * **Conversations look real.** About a fifth of posts are replies, mostly
//!   to recent posts; some posts quote others; some mention or tag.
//!
//! Every account has the password `password123`. Log in as `demo` to see a
//! following feed with about 150 accounts in it.
//!
//! The run is deterministic for a given `--seed`.

mod text;

use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, Instant},
};

use althing_domain::{time::now_ms, user::Password};
use althing_storage::{Db, DbConfig, bulk::SqlValue, posts::Timeline};
use anyhow::{Context, Result, bail};
use rand::{Rng, SeedableRng, rngs::StdRng, seq::SliceRandom};
use rand_distr::{Distribution, LogNormal, Zipf};
use ulid::Ulid;

const PASSWORD: &str = "password123";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Rows handed to the writer per transaction.
const BATCH: usize = 25_000;

struct Args {
    data_dir: PathBuf,
    users: usize,
    posts: usize,
    seed: u64,
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        data_dir: PathBuf::from("data"),
        users: 50_000,
        posts: 1_000_000,
        seed: 42,
    };
    let mut iter = std::env::args().skip(1);
    while let Some(flag) = iter.next() {
        let mut value = || iter.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--data-dir" => args.data_dir = PathBuf::from(value()?),
            "--users" => args.users = value()?.parse().context("--users must be a number")?,
            "--posts" => args.posts = value()?.parse().context("--posts must be a number")?,
            "--seed" => args.seed = value()?.parse().context("--seed must be a number")?,
            "-h" | "--help" => {
                println!(
                    "althing-seed [--data-dir data] [--users 50000] [--posts 1000000] [--seed 42]"
                );
                std::process::exit(0);
            }
            other => bail!("unknown argument {other} (try --help)"),
        }
    }
    if args.users < 200 {
        bail!("--users must be at least 200");
    }
    Ok(args)
}

/// A generated post. References to other posts are indexes into the list.
struct Post {
    id: String,
    author: u32,
    body: String,
    reply_to: Option<u32>,
    root: u32,
    quote_of: Option<u32>,
    created_at: i64,
    likes: u32,
    reposts: u32,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = parse_args()?;
    let (db, writer_task) = Db::open(&DbConfig {
        path: args.data_dir.join("althing.db"),
        read_pool_size: 4,
    })
    .await?;
    let existing = db.count("SELECT COUNT(*) FROM users").await?;
    if existing > 0 {
        bail!(
            "{} already has {existing} users; seed into an empty data directory",
            args.data_dir.display()
        );
    }

    // The search index and analytics snapshot are derived from the
    // database; ones left from an earlier database would be wrong.
    for derived in ["search", "analytics"] {
        let dir = args.data_dir.join(derived);
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
    }

    // A large page cache for the writer: the like and repost indexes are
    // written in random key order, which thrashes SQLite's 2 MB default.
    db.execute_on_writer("PRAGMA cache_size = -524288").await?; // 512 MB

    let started = Instant::now();
    let mut rng = StdRng::seed_from_u64(args.seed);
    let now = now_ms();
    let n = args.users;

    // ---------------------------------------------------------------- users
    let phase = Instant::now();
    let password_hash = althing_api::auth::hash_password(Password::parse_new(PASSWORD.into())?)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut user_ids = Vec::with_capacity(n);
    let mut usernames = Vec::with_capacity(n);
    let mut user_created = Vec::with_capacity(n);
    let mut rows = Vec::with_capacity(BATCH);
    for index in 0..n {
        let created_at = now - rng.gen_range(100 * DAY_MS..400 * DAY_MS);
        let id = ulid_at(&mut rng, created_at);
        let first = text::FIRST_NAMES
            .choose(&mut rng)
            .copied()
            .unwrap_or("alex");
        let last = text::LAST_NAMES
            .choose(&mut rng)
            .copied()
            .unwrap_or("smith");
        let (username, display_name) = if index == 0 {
            ("demo".to_owned(), "Demo Account".to_owned())
        } else {
            (
                format!("{}{index}", first.to_lowercase()),
                format!("{first} {last}"),
            )
        };
        let bio = if rng.gen_bool(0.6) {
            text::BIOS.choose(&mut rng).copied().unwrap_or_default()
        } else {
            ""
        };
        rows.push(vec![
            SqlValue::from(id.clone()),
            username.clone().into(),
            format!("{username}@seed.althing.test").into(),
            password_hash.clone().into(),
            display_name.into(),
            bio.into(),
            created_at.into(),
            created_at.into(),
        ]);
        user_ids.push(id);
        usernames.push(username);
        user_created.push(created_at);
        if rows.len() == BATCH {
            insert_users(&db, std::mem::take(&mut rows)).await?;
        }
    }
    insert_users(&db, rows).await?;
    report("users", n, phase.elapsed());

    // ---------------------------------------------------------------- follows
    // `rank[k]` is the k-th most popular account. Follow targets are drawn
    // from a Zipf distribution over ranks: a power law of follower counts.
    let phase = Instant::now();
    let mut rank: Vec<u32> = (0..u32::try_from(n)?).collect();
    rank.shuffle(&mut rng);
    // `demo` is the 100th most popular account: a busy profile and a full
    // notifications page, without being a celebrity.
    if let Some(at) = rank.iter().position(|&user| user == 0) {
        rank.swap(at, 99.min(n - 1));
    }
    let popularity = Zipf::new(u64::try_from(n)?, 1.05)?;
    let follows_per_user = LogNormal::new(3.0, 0.9)?; // median ≈ 20
    let mut followers = vec![0u32; n];
    // Who `demo` follows, in a fixed order (their conversations come from here).
    let mut demo_follows = Vec::new();
    let mut follow_rows = Vec::with_capacity(BATCH);
    let mut total_follows = 0usize;
    for follower in 0..n {
        let wanted = if follower == 0 {
            150
        } else {
            (follows_per_user.sample(&mut rng) as usize).clamp(1, 2_000)
        };
        let mut picked = HashSet::with_capacity(wanted);
        let mut attempts = 0;
        while picked.len() < wanted && attempts < wanted * 4 {
            attempts += 1;
            let target = rank[popularity.sample(&mut rng) as usize - 1] as usize;
            if target != follower && picked.insert(target) {
                followers[target] += 1;
                if follower == 0 {
                    demo_follows.push(target);
                }
                let at = user_created[follower].max(user_created[target])
                    + rng.gen_range(0..30 * DAY_MS);
                follow_rows.push(vec![
                    SqlValue::from(user_ids[follower].clone()),
                    user_ids[target].clone().into(),
                    at.min(now).into(),
                ]);
            }
        }
        total_follows += picked.len();
        if follow_rows.len() >= BATCH {
            db.bulk_insert(
                "follows",
                &["follower_id", "followee_id", "created_at"],
                std::mem::take(&mut follow_rows),
            )
            .await?;
        }
    }
    db.bulk_insert(
        "follows",
        &["follower_id", "followee_id", "created_at"],
        follow_rows,
    )
    .await?;
    report("follows", total_follows, phase.elapsed());

    // ---------------------------------------------------------------- posts
    // Generated in time order so replies and quotes point back in time.
    let phase = Instant::now();
    let activity = Zipf::new(u64::try_from(n)?, 0.7)?;
    let engagement_noise = LogNormal::new(-1.3, 1.1)?;
    let mut times: Vec<i64> = (0..args.posts)
        .map(|_| now - rng.gen_range(0..90 * DAY_MS))
        .collect();
    times.sort_unstable();

    let mut posts: Vec<Post> = Vec::with_capacity(args.posts);
    let mut reply_counts = vec![0u32; args.posts];
    let mut quote_counts = vec![0u32; args.posts];
    for (index, created_at) in times.into_iter().enumerate() {
        let author = rank[activity.sample(&mut rng) as usize - 1];
        let roll: f64 = rng.r#gen();
        let mut reply_to = None;
        let mut quote_of = None;
        if index > 0 && roll < 0.22 {
            reply_to = Some(recent(&mut rng, index));
        } else if index > 0 && roll < 0.25 {
            quote_of = Some(recent(&mut rng, index));
        }
        if let Some(parent) = reply_to {
            reply_counts[parent as usize] += 1;
        }
        if let Some(quoted) = quote_of {
            quote_counts[quoted as usize] += 1;
        }
        let root = match reply_to {
            Some(parent) => posts[parent as usize].root,
            None => u32::try_from(index)?,
        };
        let mention = rng
            .gen_bool(0.05)
            .then(|| usernames[rank[popularity.sample(&mut rng) as usize - 1] as usize].as_str());
        let mut body = text::post_body(&mut rng, mention);
        // A burst of posts about a few topics in the last day: trends.
        if now - created_at < DAY_MS && rng.gen_bool(0.25) {
            let weights = [6, 3, 2];
            let pick = rand::distributions::WeightedIndex::new(weights)?.sample(&mut rng);
            body.push_str(" #");
            body.push_str(text::SPIKE_TAGS[pick]);
        }

        // Reach grows with audience (sub-linearly), times a long-tailed draw.
        let audience = f64::from(followers[author as usize] + 5);
        let likes = (audience.powf(0.5) * engagement_noise.sample(&mut rng)) as u32;
        let likes = likes.min(u32::try_from(n / 5)?);
        let reposts = (f64::from(likes) * rng.gen_range(0.0..0.15)) as u32;

        posts.push(Post {
            id: ulid_at(&mut rng, created_at),
            author,
            body,
            reply_to,
            root,
            quote_of,
            created_at,
            likes,
            reposts,
        });
    }

    let mut rows = Vec::with_capacity(BATCH);
    for (index, post) in posts.iter().enumerate() {
        rows.push(vec![
            SqlValue::from(post.id.clone()),
            user_ids[post.author as usize].clone().into(),
            post.body.clone().into(),
            post.reply_to.map(|p| posts[p as usize].id.clone()).into(),
            posts[post.root as usize].id.clone().into(),
            post.quote_of.map(|p| posts[p as usize].id.clone()).into(),
            i64::from(reply_counts[index]).into(),
            i64::from(post.likes).into(),
            i64::from(post.reposts).into(),
            i64::from(quote_counts[index]).into(),
            post.created_at.into(),
        ]);
        if rows.len() == BATCH {
            insert_posts(&db, std::mem::take(&mut rows)).await?;
        }
    }
    insert_posts(&db, rows).await?;
    report("posts", posts.len(), phase.elapsed());

    // ---------------------------------------------------------------- likes and reposts
    let phase = Instant::now();
    let mut like_rows = Vec::with_capacity(BATCH);
    let mut repost_rows = Vec::with_capacity(BATCH);
    let (mut total_likes, mut total_reposts) = (0usize, 0usize);
    for post in &posts {
        for (count, rows) in [
            (post.likes, &mut like_rows),
            (post.reposts, &mut repost_rows),
        ] {
            let mut who = HashSet::with_capacity(count as usize);
            while who.len() < count as usize {
                who.insert(rng.gen_range(0..n));
            }
            for user in who {
                let at = (post.created_at + rng.gen_range(0..2 * DAY_MS)).min(now);
                rows.push(vec![
                    SqlValue::from(ulid_at(&mut rng, at)),
                    user_ids[user].clone().into(),
                    post.id.clone().into(),
                    at.into(),
                ]);
            }
        }
        total_likes += post.likes as usize;
        total_reposts += post.reposts as usize;
        if like_rows.len() >= BATCH {
            insert_reactions(&db, "likes", std::mem::take(&mut like_rows)).await?;
        }
        if repost_rows.len() >= BATCH {
            insert_reactions(&db, "reposts", std::mem::take(&mut repost_rows)).await?;
        }
    }
    insert_reactions(&db, "likes", like_rows).await?;
    insert_reactions(&db, "reposts", repost_rows).await?;
    report("likes", total_likes, phase.elapsed());
    println!("{:>12} reposts", group(total_reposts));

    // Recent activity aimed at `demo`, queued as outbox events: the server's
    // dispatcher turns them into notifications when it starts, the same way
    // it handles live activity.
    for sql in DEMO_EVENTS {
        db.execute_on_writer(sql).await?;
    }
    let queued = db
        .count("SELECT COUNT(*) FROM outbox_events WHERE processed_at IS NULL")
        .await?;
    println!(
        "{:>12} events queued for @demo's notifications",
        group(usize::try_from(queued)?)
    );

    // ---------------------------------------------------------------- messages
    let phase = Instant::now();
    let message_count = seed_messages(&db, &mut rng, &user_ids, &demo_follows, now).await?;
    report("messages", message_count, phase.elapsed());

    // ---------------------------------------------------------------- stories
    let phase = Instant::now();
    let story_count = seed_stories(
        &db,
        &mut rng,
        &args.data_dir.join("media"),
        &user_ids,
        &demo_follows,
        now,
    )
    .await?;
    report("stories", story_count, phase.elapsed());

    // ------------------------------------------------------------- hashtags
    // Posts were bulk-inserted without their hashtags; extract them now
    // (the server would otherwise do it at its first start).
    let phase = Instant::now();
    db.discovery().backfill_hashtags().await?;
    let tags = db.count("SELECT COUNT(*) FROM post_hashtags").await?;
    report("hashtag uses", usize::try_from(tags)?, phase.elapsed());

    let phase = Instant::now();
    db.execute_on_writer("ANALYZE").await?;
    println!("{:>12} ANALYZE in {:.1?}", "", phase.elapsed());

    // ---------------------------------------------------------------- summary
    let mut sorted = followers.clone();
    sorted.sort_unstable();
    let pct = |p: f64| sorted[((sorted.len() - 1) as f64 * p) as usize];
    println!("\nFollower counts (a power law):");
    println!(
        "  median {}   p90 {}   p99 {}   p99.9 {}   max {}",
        pct(0.5),
        pct(0.9),
        pct(0.99),
        pct(0.999),
        sorted.last().copied().unwrap_or(0)
    );
    let mut top: Vec<(u32, usize)> = followers.iter().copied().zip(0..).collect();
    top.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.0));
    let top: Vec<String> = top
        .iter()
        .take(5)
        .map(|(count, user)| format!("@{} ({})", usernames[*user], group(*count as usize)))
        .collect();
    println!("  most followed: {}", top.join(", "));

    // ---------------------------------------------------------------- feed latency
    println!("\nFollowing feed, first page of 20 (fan-out on read):");
    for (label, user) in [
        ("@demo (150 follows)", 0usize),
        ("median account", rank[n / 2] as usize),
    ] {
        let timing = time_feed(&db, &user_ids[user]).await?;
        println!("  {label:<24} {timing}");
    }

    println!(
        "\nDone in {:.1?}. Log in as demo / {PASSWORD} (every account uses that password).",
        started.elapsed()
    );
    drop(db);
    writer_task.shutdown(Duration::from_secs(30)).await;
    Ok(())
}

/// Outbox events for the latest likes, reposts, follows, replies and quotes
/// that `demo` would be notified about (most recent first, capped).
const DEMO_EVENTS: [&str; 4] = [
    "INSERT INTO outbox_events (id, kind, payload, created_at) \
     SELECT 'seed-like-' || l.id, 'like.created', \
            json_object('user_id', l.user_id, 'post_id', l.post_id, 'author_id', p.author_id), l.created_at \
     FROM likes l JOIN posts p ON p.id = l.post_id \
     WHERE p.author_id = (SELECT id FROM users WHERE username = 'demo') \
     ORDER BY l.created_at DESC LIMIT 2000",
    "INSERT INTO outbox_events (id, kind, payload, created_at) \
     SELECT 'seed-repost-' || r.id, 'repost.created', \
            json_object('user_id', r.user_id, 'post_id', r.post_id, 'author_id', p.author_id), r.created_at \
     FROM reposts r JOIN posts p ON p.id = r.post_id \
     WHERE p.author_id = (SELECT id FROM users WHERE username = 'demo') \
     ORDER BY r.created_at DESC LIMIT 400",
    "INSERT INTO outbox_events (id, kind, payload, created_at) \
     SELECT 'seed-follow-' || f.follower_id, 'follow.created', \
            json_object('follower_id', f.follower_id, 'followee_id', f.followee_id), f.created_at \
     FROM follows f WHERE f.followee_id = (SELECT id FROM users WHERE username = 'demo') \
     ORDER BY f.created_at DESC LIMIT 400",
    "INSERT INTO outbox_events (id, kind, payload, created_at) \
     SELECT 'seed-post-' || p.id, 'post.created', \
            json_object('post_id', p.id, 'author_id', p.author_id, 'reply_to_id', p.reply_to_id), p.created_at \
     FROM posts p LEFT JOIN posts parent ON parent.id = p.reply_to_id \
                  LEFT JOIN posts quoted ON quoted.id = p.quote_of_id \
     WHERE (SELECT id FROM users WHERE username = 'demo') IN (parent.author_id, quoted.author_id) \
     ORDER BY p.created_at DESC LIMIT 300",
];

/// Conversations for `demo`: one-to-one chats with people they follow (one
/// of them long, to show the virtualized chat), a few message requests from
/// strangers, and two groups. Returns how many messages were written.
async fn seed_messages(
    db: &Db,
    rng: &mut StdRng,
    user_ids: &[String],
    demo_follows: &[usize],
    now: i64,
) -> Result<usize> {
    const DIRECT: usize = 16;
    const REQUESTS: usize = 3;
    const HOUR_MS: i64 = 60 * 60 * 1000;
    let demo = &user_ids[0];
    let followed: HashSet<usize> = demo_follows.iter().copied().collect();
    let strangers: Vec<usize> = (1..user_ids.len())
        .filter(|user| !followed.contains(user))
        .collect();

    // (members, title, demo's status), most recently active first.
    let mut plans: Vec<(Vec<usize>, Option<&str>, &str)> = Vec::new();
    for (index, &friend) in demo_follows.iter().take(DIRECT).enumerate() {
        plans.push((vec![0, friend], None, "accepted"));
        if index == 1 || index == 6 {
            let start = DIRECT + plans.len() * 2;
            let members: Vec<usize> = std::iter::once(0)
                .chain(demo_follows.iter().skip(start).take(4).copied())
                .collect();
            let title = text::GROUP_TITLES.choose(rng).copied();
            plans.push((members, title, "accepted"));
        }
    }
    for &stranger in strangers.choose_multiple(rng, REQUESTS) {
        plans.insert(
            rng.gen_range(0..plans.len()),
            (vec![0, stranger], None, "request"),
        );
    }

    let (mut conversations, mut members, mut messages, mut reactions) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut end = now - rng.gen_range(2 * 60_000..20 * 60_000);
    let mut accepted_seen = 0;
    for (people, title, demo_status) in plans {
        // The three most recent chats end with a few messages demo hasn't read.
        let unread = if demo_status == "accepted" && accepted_seen < 3 {
            rng.gen_range(1..=3)
        } else {
            0
        };
        let long = demo_status == "accepted" && accepted_seen == 2;
        if demo_status == "accepted" {
            accepted_seen += 1;
        }
        let group = title.is_some() || people.len() > 2;
        let count = match (long, demo_status) {
            (true, _) => 600,
            (_, "request") => rng.gen_range(1..=2),
            _ => rng.gen_range(6..=45),
        };
        let span = rng
            .gen_range(2 * DAY_MS..30 * DAY_MS)
            .min(count as i64 * 6 * HOUR_MS);
        let start = end - span;
        let latest = end - count as i64;
        let mut times: Vec<i64> = (0..count).map(|_| rng.gen_range(start..latest)).collect();
        times.sort_unstable();
        // The last message lands at `end`, so the inbox order is as planned.
        if let Some(last) = times.last_mut() {
            *last = latest;
        }
        let conversation = ulid_at(rng, start - 60_000);
        let creator = if demo_status == "request" {
            people[1]
        } else {
            people[0]
        };

        let mut ids = Vec::with_capacity(count + 1);
        if let Some(title) = title {
            let id = ulid_at(rng, start - 30_000);
            messages.push(vec![
                SqlValue::from(id.clone()),
                conversation.clone().into(),
                user_ids[creator].clone().into(),
                "system".into(),
                format!("created the group “{title}”").into(),
                (start - 30_000).into(),
            ]);
            ids.push((id, creator));
        }
        // Senders take turns in bursts; requests are all from the stranger.
        let mut sender = if demo_status == "request" {
            1
        } else {
            rng.gen_range(0..people.len())
        };
        for (i, at) in times.iter().enumerate() {
            let at = at + i as i64; // strictly increasing
            if i + unread >= count {
                sender = rng.gen_range(1..people.len());
            } else if demo_status != "request" && rng.gen_bool(0.45) {
                sender = (sender + rng.gen_range(1..people.len())) % people.len();
            }
            let id = ulid_at(rng, at);
            let body = text::CHAT_LINES.choose(rng).copied().unwrap_or("hi");
            messages.push(vec![
                SqlValue::from(id.clone()),
                conversation.clone().into(),
                user_ids[people[sender]].clone().into(),
                "text".into(),
                body.into(),
                at.into(),
            ]);
            if rng.gen_bool(0.08) && demo_status != "request" {
                let reactor = people[(sender + 1) % people.len()];
                reactions.push(vec![
                    SqlValue::from(id.clone()),
                    user_ids[reactor].clone().into(),
                    ["❤️", "😂", "🔥", "👍"]
                        .choose(rng)
                        .copied()
                        .unwrap_or("❤️")
                        .into(),
                    (at + 30_000).into(),
                ]);
            }
            ids.push((id, people[sender]));
        }
        let last_id = ids.last().map(|(id, _)| id.clone()).unwrap_or_default();

        conversations.push(vec![
            SqlValue::from(conversation.clone()),
            if group { "group" } else { "direct" }.into(),
            (!group)
                .then(|| althing_domain::message::direct_key(demo, &user_ids[people[1]]))
                .into(),
            title.unwrap_or_default().into(),
            user_ids[creator].clone().into(),
            (start - 60_000).into(),
            last_id.clone().into(),
        ]);
        for &person in &people {
            // The newest few chats have something unread for demo.
            let read = if person == 0 && demo_status == "request" {
                None
            } else if person == 0 && unread > 0 {
                ids.len().checked_sub(unread + 1).map(|i| ids[i].0.clone())
            } else {
                Some(last_id.clone())
            };
            members.push(vec![
                SqlValue::from(conversation.clone()),
                user_ids[person].clone().into(),
                if person == 0 { demo_status } else { "accepted" }.into(),
                read.into(),
                last_id.clone().into(),
                (start - 60_000).into(),
            ]);
        }
        end -= rng.gen_range(HOUR_MS..30 * HOUR_MS);
    }

    let total = messages.len();
    db.bulk_insert(
        "conversations",
        &[
            "id",
            "kind",
            "direct_key",
            "title",
            "created_by",
            "created_at",
            "last_message_id",
        ],
        conversations,
    )
    .await?;
    db.bulk_insert(
        "messages",
        &[
            "id",
            "conversation_id",
            "sender_id",
            "kind",
            "body",
            "created_at",
        ],
        messages,
    )
    .await?;
    db.bulk_insert(
        "conversation_members",
        &[
            "conversation_id",
            "user_id",
            "status",
            "last_read_id",
            "sort_key",
            "joined_at",
        ],
        members,
    )
    .await?;
    db.bulk_insert(
        "message_reactions",
        &["message_id", "user_id", "emoji", "created_at"],
        reactions,
    )
    .await?;
    Ok(total)
}

/// Live stories: about thirty of the accounts `demo` follows have posted in
/// the last day (demo has already watched some), and so has `demo`, with a
/// crowd of viewers. Images are generated gradients, encoded like uploads.
async fn seed_stories(
    db: &Db,
    rng: &mut StdRng,
    media_dir: &std::path::Path,
    user_ids: &[String],
    demo_follows: &[usize],
    now: i64,
) -> Result<usize> {
    const HOUR_MS: i64 = 60 * 60 * 1000;
    let story_dir = media_dir.join("stories");
    std::fs::create_dir_all(&story_dir)?;

    // (author, created_at, palette, caption) for each story.
    let mut authors: Vec<usize> = demo_follows.to_vec();
    authors.shuffle(rng);
    authors.truncate(30);
    let mut plans = Vec::new();
    for &author in &authors {
        let count = *[1, 1, 1, 2, 2, 3].choose(rng).unwrap_or(&1);
        let mut at = now - rng.gen_range(2 * HOUR_MS..23 * HOUR_MS);
        for _ in 0..count {
            plans.push((author, at));
            at = (at + rng.gen_range(10 * 60_000..3 * HOUR_MS)).min(now - 60_000);
        }
    }
    plans.push((0, now - 5 * HOUR_MS));
    plans.push((0, now - 90 * 60_000));

    let jobs: Vec<(String, u64, &str)> = plans
        .iter()
        .map(|&(_, at)| {
            (
                ulid_at(rng, at),
                rng.r#gen(),
                text::STORY_CAPTIONS.choose(rng).copied().unwrap_or(""),
            )
        })
        .collect();
    // Encoding is the slow part: spread it over the cores.
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let images: Vec<althing_media::StoryImage> = std::thread::scope(|scope| {
        let chunk = jobs.len().div_ceil(threads);
        let handles: Vec<_> = jobs
            .chunks(chunk.max(1))
            .map(|jobs| {
                scope.spawn(move || {
                    jobs.iter()
                        .map(|(_, seed, _)| story_image(*seed))
                        .collect::<Result<Vec<_>>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("story encoder panicked"))
            .collect::<Result<Vec<Vec<_>>>>()
            .map(|chunks| chunks.into_iter().flatten().collect())
    })?;

    let mut stories = Vec::with_capacity(plans.len());
    let mut views = Vec::new();
    // Demo has watched about a third of the accounts in their tray.
    let watched: HashSet<usize> = authors
        .iter()
        .copied()
        .filter(|_| rng.gen_bool(0.35))
        .collect();
    for (((author, at), (id, _, caption)), image) in plans.iter().zip(&jobs).zip(images) {
        let path = format!("stories/{id}.{}", althing_media::ProcessedImage::EXTENSION);
        std::fs::write(media_dir.join(&path), &image.image.bytes)?;
        stories.push(vec![
            SqlValue::from(id.as_str()),
            user_ids[*author].as_str().into(),
            path.into(),
            i64::from(image.image.width).into(),
            i64::from(image.image.height).into(),
            image.blurhash.into(),
            (*caption).into(),
            (*at).into(),
            (at + 24 * HOUR_MS).into(),
        ]);
        let audience = if *author == 0 {
            40
        } else {
            rng.gen_range(3..25)
        };
        let mut seen_by = HashSet::new();
        if *author != 0 && watched.contains(author) {
            seen_by.insert(0);
        }
        while seen_by.len() < audience {
            let viewer = rng.gen_range(1..user_ids.len());
            if viewer != *author {
                seen_by.insert(viewer);
            }
        }
        for viewer in seen_by {
            views.push(vec![
                SqlValue::from(id.as_str()),
                user_ids[viewer].as_str().into(),
                rng.gen_range(*at..now).into(),
            ]);
        }
    }
    let count = stories.len();
    db.bulk_insert(
        "stories",
        &[
            "id",
            "author_id",
            "image_path",
            "width",
            "height",
            "blurhash",
            "caption",
            "created_at",
            "expires_at",
        ],
        stories,
    )
    .await?;
    db.bulk_insert(
        "story_views",
        &["story_id", "viewer_id", "viewed_at"],
        views,
    )
    .await?;
    Ok(count)
}

/// A 9:16 abstract image: a diagonal gradient between two colors from a
/// palette, a soft disc and a band of fine stripes, plus a little grain.
fn story_image(seed: u64) -> Result<althing_media::StoryImage> {
    const W: u32 = 720;
    const H: u32 = 1280;
    const PALETTES: &[([u8; 3], [u8; 3], [u8; 3])] = &[
        ([238, 75, 0], [255, 196, 120], [255, 244, 230]),
        ([18, 38, 74], [62, 120, 178], [236, 196, 120]),
        ([24, 24, 27], [82, 82, 91], [238, 75, 0]),
        ([16, 72, 60], [134, 188, 150], [244, 236, 214]),
        ([94, 36, 92], [232, 120, 120], [255, 214, 170]),
        ([230, 226, 216], [196, 186, 168], [30, 30, 30]),
        ([10, 30, 60], [240, 120, 60], [255, 230, 200]),
        ([60, 20, 20], [200, 70, 40], [250, 210, 120]),
    ];
    let mut rng = StdRng::seed_from_u64(seed);
    let (a, b, accent) = PALETTES[rng.gen_range(0..PALETTES.len())];
    let angle: f64 = rng.gen_range(0.0..std::f64::consts::TAU);
    let (dx, dy) = (angle.cos(), angle.sin());
    let (cx, cy) = (
        rng.gen_range(0.2..0.8) * f64::from(W),
        rng.gen_range(0.2..0.7) * f64::from(H),
    );
    let radius = rng.gen_range(0.18..0.38) * f64::from(W);
    let band = rng.gen_range(0.55..0.85) * f64::from(H);
    let mix = |x: u8, y: u8, t: f64| (f64::from(x) + (f64::from(y) - f64::from(x)) * t) as u8;

    let mut grain = StdRng::seed_from_u64(seed ^ 0xA5A5);
    let buffer = image::RgbImage::from_fn(W, H, |x, y| {
        let (fx, fy) = (f64::from(x), f64::from(y));
        let t = (((fx / f64::from(W) - 0.5) * dx + (fy / f64::from(H) - 0.5) * dy) + 0.5)
            .clamp(0.0, 1.0);
        let mut px = [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)];
        let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
        let disc = (1.0 - (d - radius) / 3.0).clamp(0.0, 1.0) * 0.92;
        let stripe = if fy > band && fy < band + 120.0 && (y / 6) % 2 == 0 {
            0.35
        } else {
            0.0
        };
        let cover = f64::max(disc, stripe);
        for (channel, value) in px.iter_mut().enumerate() {
            let shaded = mix(*value, accent[channel], cover);
            let noise: i16 = grain.gen_range(-6..=6);
            *value = (i16::from(shaded) + noise).clamp(0, 255) as u8;
        }
        image::Rgb(px)
    });
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(buffer).write_to(&mut png, image::ImageFormat::Png)?;
    Ok(althing_media::process_story_image(png.get_ref())?)
}

/// A post index skewed towards the most recent ones (log-uniform distance),
/// the way conversations cluster around new posts.
fn recent(rng: &mut StdRng, index: usize) -> u32 {
    let max_distance = (index as f64).ln();
    let distance = rng.gen_range(0.0..=max_distance).exp() as usize;
    u32::try_from(index.saturating_sub(distance.clamp(1, index))).unwrap_or(0)
}

/// A ULID whose timestamp is `at`, so IDs sort by the generated time.
fn ulid_at(rng: &mut StdRng, at: i64) -> String {
    Ulid::from_parts(u64::try_from(at).unwrap_or(0), rng.r#gen()).to_string()
}

async fn insert_users(db: &Db, rows: Vec<Vec<SqlValue>>) -> Result<()> {
    db.bulk_insert(
        "users",
        &[
            "id",
            "username",
            "email",
            "password_hash",
            "display_name",
            "bio",
            "created_at",
            "updated_at",
        ],
        rows,
    )
    .await?;
    Ok(())
}

async fn insert_posts(db: &Db, rows: Vec<Vec<SqlValue>>) -> Result<()> {
    db.bulk_insert(
        "posts",
        &[
            "id",
            "author_id",
            "body",
            "reply_to_id",
            "root_id",
            "quote_of_id",
            "reply_count",
            "like_count",
            "repost_count",
            "quote_count",
            "created_at",
        ],
        rows,
    )
    .await?;
    Ok(())
}

async fn insert_reactions(db: &Db, table: &'static str, rows: Vec<Vec<SqlValue>>) -> Result<()> {
    db.bulk_insert(table, &["id", "user_id", "post_id", "created_at"], rows)
        .await?;
    Ok(())
}

/// Median and p95 of 30 first-page loads of `user`'s following feed.
async fn time_feed(db: &Db, user: &str) -> Result<String> {
    let mut samples = Vec::with_capacity(30);
    let mut items = 0;
    for _ in 0..30 {
        let started = Instant::now();
        let page = db
            .posts()
            .timeline(user, Timeline::Following, None, 20)
            .await?;
        samples.push(started.elapsed());
        items = page.entries.len();
    }
    samples.sort_unstable();
    Ok(format!(
        "median {:.2?}   p95 {:.2?}   ({items} items)",
        samples[samples.len() / 2],
        samples[samples.len() * 95 / 100]
    ))
}

fn report(what: &str, count: usize, took: Duration) {
    let rate = count as f64 / took.as_secs_f64().max(0.001);
    println!(
        "{:>12} {what:<8} in {took:>8.1?}  ({}/s)",
        group(count),
        group(rate as usize)
    );
}

/// 1234567 → "1,234,567".
fn group(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
