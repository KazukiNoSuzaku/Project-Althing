//! How long ranking takes for feeds of different sizes.
//!
//! `cargo bench -p althing-ranking`

use std::{collections::HashMap, hint::black_box};

use althing_ranking::{Candidate, Interests, rank};
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};

const NOW: i64 = 1_800_000_000_000;

/// A deterministic mix like a real gather step produces: mostly people you
/// follow, a power-law of authors and engagement, some recommendations.
fn candidates(count: usize) -> Vec<Candidate> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    (0..count)
        .map(|index| {
            let roll = next();
            let author = (roll % 1_000) * (roll % 1_000) / 1_000; // skewed towards low IDs
            let in_network = roll % 10 < 7;
            Candidate {
                post_id: format!("{index:026}"),
                author_id: format!("user{author}"),
                created_at: NOW - i64::try_from(next() % (72 * 3_600_000)).unwrap_or(0),
                likes: i64::try_from((next() % 1_000).pow(2) / 1_000).unwrap_or(0),
                reposts: i64::try_from(next() % 20).unwrap_or(0),
                replies: i64::try_from(next() % 30).unwrap_or(0),
                has_media: roll % 4 == 0,
                hashtags: if roll % 5 == 0 {
                    vec![format!("tag{}", roll % 40)]
                } else {
                    Vec::new()
                },
                in_network,
                liked_by_following: if in_network {
                    0
                } else {
                    i64::try_from(roll % 4).unwrap_or(0)
                },
                liked_by: (!in_network).then(|| "friend".to_owned()),
            }
        })
        .collect()
}

fn interests() -> Interests {
    Interests {
        authors: (0..50)
            .map(|n| (format!("user{n}"), 1.0 / f64::from(n + 1)))
            .collect(),
        tags: (0..10)
            .map(|n| (format!("tag{n}"), 1.0 - f64::from(n) / 10.0))
            .collect::<HashMap<_, _>>(),
    }
}

fn bench_rank(c: &mut Criterion) {
    let interests = interests();
    let mut group = c.benchmark_group("rank");
    for count in [250, 1_000, 4_000] {
        let input = candidates(count);
        group.throughput(Throughput::Elements(count as u64));
        group.bench_with_input(BenchmarkId::new("top_300", count), &input, |b, input| {
            b.iter_batched(
                || input.clone(),
                |candidates| black_box(rank(candidates, &interests, NOW, 300)),
                criterion::BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

criterion_group!(benches, bench_rank);
criterion_main!(benches);
