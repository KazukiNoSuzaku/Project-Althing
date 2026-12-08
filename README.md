# Althing

A social media application built with a Rust backend: posts, threads, images, stories, direct messages,
real-time notifications and a ranked feed.

- **Backend:** Rust · Tokio · Axum · SQLite (sqlx, single-writer actor) · DuckDB (analytics) · Tantivy (search)
- **Frontend:** React · TypeScript · Tailwind · TanStack Query, plus Rust compiled to WASM for image processing

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the design and [docs/ROADMAP.md](docs/ROADMAP.md) for progress.

## Prerequisites
- Rust (stable), installed with [rustup](https://rustup.rs), plus the WebAssembly target and bindgen CLI:
  ```sh
  rustup target add wasm32-unknown-unknown
  cargo install wasm-bindgen-cli --version 0.2.130 --locked   # must match Cargo.lock
  ```
- Node.js 20+ and pnpm

## Run in development

```sh
cp .env.example .env

# Terminal 1: API server on :8080
cargo run -p althing-server

# Terminal 2: UI with hot reload on :5173 (forwards /api to :8080).
# `pnpm dev` first compiles the Rust image module to WebAssembly.
cd web && pnpm install && pnpm dev
```

Open http://localhost:5173.

## Run as a single server

```sh
(cd web && pnpm install && pnpm build)
cargo run --release -p althing-server
```

Open http://localhost:8080. The Rust server serves the built UI, which can be
installed as an app (PWA) and keeps working offline: the last feeds you saw are
readable, and posts written offline are sent when you reconnect.

Behind a reverse proxy, set `ALTHING_TRUST_PROXY=true` so rate limits see the
client's address (from `X-Forwarded-For`) instead of the proxy's.

## Load a large demo dataset

```sh
cargo run --release -p althing-seed -- --data-dir data   # 50k users, 1M posts, ~10M likes: ~25 min, ~4 GB
cargo run --release -p althing-seed -- --data-dir data --users 5000 --posts 100000   # ~1 min
```

The data directory must be empty (stop the server first). Follower counts
follow a power law, replies cluster around recent posts, and engagement grows
with an author's audience. Every account's password is `password123`; log in
as `demo` to see a full following feed, a busy notifications page (the
seed queues recent activity on demo's posts as outbox events; the server turns
them into notifications when it starts) and an inbox: about twenty
conversations, two groups (one of them 600 messages long), a few unread chats
and three message requests. About thirty of the people demo follows have live
stories (demo has watched some), and demo has two of their own, with 40
viewers each. A few hashtags spike in the last day, so Explore
has something trending. At the end the tool prints the
follower distribution and the following-feed latency it measured.

The data directory holds `althing.db` (SQLite, the source of truth),
`media/` (uploaded images), `search/` (the Tantivy index) and `analytics/`
(the latest DuckDB snapshot as Parquet files, readable by any Parquet tool).
`search/` and `analytics/` are derived: delete them and the server rebuilds
them at startup (the search index for 60k posts takes under a second).

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace            # also regenerates web/src/api/generated (TypeScript types)
cargo bench -p althing-ranking    # For You ranking (see docs/BENCHMARKS.md)
cargo bench -p althing-storage    # fan-out on read vs fan-out on write
(cd web && pnpm typecheck && pnpm build)
```

## Repository layout

```
crates/domain    core types (IDs, validated values); no I/O
crates/storage   SQLite setup, writer actor, migrations, repositories
crates/media     image decoding, cropping and WebP encoding (shared with the browser)
crates/realtime  in-memory hub: a broadcast channel per online user (presence)
crates/search    Tantivy search: posts and people, typo-tolerant, as you type
crates/analytics DuckDB analytics: Parquet snapshots, trending hashtags, who to follow
crates/ranking   For You ranking: score, diversify (pure, benchmarked)
crates/unfurl    link previews: SSRF-safe fetcher, Open Graph reader
crates/api       Axum routes, auth and sessions, middleware, error mapping,
                 WebSocket endpoint, outbox dispatcher, search indexer
crates/wasm      Rust compiled to WebAssembly: image preparation in the browser
crates/server    the `althing` binary: config, logging, startup and shutdown
crates/seed      `althing-seed`: generates a large, realistic dataset
migrations/      SQL migrations (embedded into the binary)
scripts/         build helpers (WASM build)
web/             React frontend
docs/            architecture, roadmap, benchmarks, architecture decision records
```
