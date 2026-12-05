# Althing

A social media application built with a Rust backend: posts, threads, images, stories, direct messages,
real-time notifications and a ranked feed.

- **Backend:** Rust · Tokio · Axum · SQLite (sqlx, single-writer actor) · DuckDB (analytics) · Tantivy (search)
- **Frontend:** React · TypeScript · Tailwind · TanStack Query, plus Rust compiled to WASM for image processing

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the design and [docs/ROADMAP.md](docs/ROADMAP.md) for progress.

## Prerequisites
- Rust (stable), installed with [rustup](https://rustup.rs)
- Node.js 20+ and pnpm

## Run in development

```sh
cp .env.example .env

# Terminal 1: API server on :8080
cargo run -p althing-server

# Terminal 2: UI with hot reload on :5173 (forwards /api to :8080)
cd web && pnpm install && pnpm dev
```

Open http://localhost:5173.

## Run as a single server

```sh
(cd web && pnpm install && pnpm build)
cargo run --release -p althing-server
```

Open http://localhost:8080. The Rust server serves the built UI.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd web && pnpm typecheck && pnpm build)
```

## Repository layout

```
crates/domain    core types (IDs, validated values); no I/O
crates/storage   SQLite setup, writer actor, migrations, repositories
crates/api       Axum routes, middleware, error mapping
crates/server    the `althing` binary: config, logging, startup and shutdown
migrations/      SQL migrations (embedded into the binary)
web/             React frontend
docs/            architecture, roadmap, architecture decision records
```
