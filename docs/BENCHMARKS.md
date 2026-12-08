# Benchmarks

Criterion benchmarks for two hot paths: building a Following timeline and
ranking a For You session. Measured on an Apple M5 (16 GB) with release builds
and SQLite in WAL mode on the internal SSD. These are medians from Criterion;
expect around ±5% between runs.

```sh
cargo bench -p althing-storage --bench fanout   # fan-out on read vs write
cargo bench -p althing-ranking --bench rank      # For You ranking
```

## Fan-out on read vs fan-out on write

**Question.** Althing builds the Following timeline when it is read, as a
bounded merge of the newest posts of each followed account
(`Timeline::Following`). The usual alternative is to copy every new post into
each follower's materialized `home_timeline` when it is written. Which is better
at this scale?

**Fixture** (`crates/storage/benches/fanout.rs`). The fixture is deterministic,
so every run uses the same graph.

- 3,000 users and 74,625 follows, with a power-law out-degree (Pareto with
  α = 1.6, minimum 10). Targets are skewed toward a few popular accounts.
- One celebrity followed by all 2,999 other users.
- 30,000 posts.
- The materialized `home_timeline` holds 776,250 rows, which is 26× the post
  count.
- Before measuring, the bench checks that both strategies return the same page.

### Reading one 20-post page

Both strategies use the same batch `get_many` to load the posts.

| Viewer             | Fan-out on read | Fan-out on write |
| ------------------ | --------------: | ---------------: |
| Follows 30         |          540 µs |           266 µs |
| Follows 1,000      |          4.2 ms |           258 µs |

### Publishing one post

| Author                     | Fan-out on read | Fan-out on write |
| -------------------------- | --------------: | ---------------: |
| Typical (15 followers)     |           71 µs |           376 µs |
| Celebrity (2,999 followers)|           73 µs |          58.8 ms |

**Reading the results**

- **Fan-out on write costs time on writes and space on disk.**
  - The cost of a write grows with the author's follower count. One celebrity
    post costs about 800 times as much as a normal post, and it holds the single
    SQLite writer for about 60 ms. Every other write in the app waits behind it.
  - The materialized table is 26 times the size of `posts`, even at this small
    scale.
- **Fan-out on read costs time on reads.** The cost grows with how many
  accounts the viewer follows. For a typical viewer the cost is the index-seek
  merge: about 0.5 ms, roughly 2 times the materialized read. A viewer who
  follows 1,000 accounts pays 4 ms. That is slower, but still well under a
  frame budget.
- **Decision: keep fan-out on read.**
  - Althing has one writer, so a write that grows with follower count is the
    expensive kind. A read that grows with how many accounts the viewer follows
    runs on the read pool in parallel and is cheap.
  - Fan-out on read also needs no backfill when someone follows or unfollows,
    and no cleanup when a post is deleted or an account is blocked.
- **At larger scale** the usual answer is a hybrid, the design X/Twitter
  describes:
  - Materialize timelines for normal authors.
  - Merge celebrity posts in at read time.
  - Above roughly 10,000 followers, skip the fan-out.

  The bench gives the numbers needed to place that threshold.

## For You ranking

`crates/ranking/benches/rank.rs` uses synthetic candidates: 70% from followed
accounts and 30% recommended, with authors and likes skewed by a power law. For each size it ranks a full 300-post session. The steps are to
merge duplicates, score, sort, and diversify.

| Candidates | Time    |
| ---------: | ------: |
|        250 |  142 µs |
|      1,000 |  459 µs |
|      4,000 |  1.7 ms |

- **Optimisation.** The first version removed each pick from a `Vec`, which
  made the diversify step O(n · limit) in memory moves. Picks now leave a
  tombstone and a head index skips past them.
  - Before: 217 µs, 1.44 ms and 5.24 ms for the three sizes.
  - After: about 3 times faster at 1,000 and 4,000 candidates.
- **In context.**
  - A real session gathers 400 to 1,000 candidates, so ranking takes under
    1 ms. The SQLite candidate queries cost more than ranking does.
  - A session is built once and then paged from memory for 30 minutes, so
    ranking runs about once per user per visit, not once per page.
