# Althing Architecture

Althing is a social media application (posts, threads, images, stories, messages, real-time notifications)
built as a **Rust modular monolith**: one binary, with modules separated by clear boundaries.

## System overview

```
Browser: React + TypeScript + Tailwind · TanStack Query
         Rust → WASM module for image processing in the browser
             │ REST /api/v1                │ WebSocket /api/v1/ws
             ▼                             ▼
One Rust binary (Tokio + Axum)
  Tower middleware: request ID · tracing · compression · rate limit · session auth
  Axum routers  →  domain services  →  repository layer
  ├─ SQLite: one writer actor + read-only connection pool
  ├─ Outbox events → background workers (notifications, fan-out, media, expiry)
  ├─ Realtime hub (broadcast channels per user and per conversation)
  ├─ Tantivy search index (single indexer actor)
  └─ DuckDB analytics over Parquet snapshots (trending, ranking signals)
```

## Crates

| Crate | Responsibility | May depend on |
|---|---|---|
| `domain` | Entities, newtype IDs, validated value types, domain events. No I/O. | — |
| `storage` | SQLite connection setup, writer actor, migrations, repositories | `domain` |
| `api` | Axum routers, extractors, request and response types, error mapping, middleware | `domain`, `storage` |
| `server` | Configuration, logging, wiring everything together, shutdown | all |
| *(later)* `media`, `search`, `realtime`, `feed`, `analytics`, `worker`, `wasm-client` | See [ROADMAP](ROADMAP.md) | |

Dependencies point one way only: `domain` sits at the bottom and depends on nothing.

## Key decisions
- [ADR 0001: Modular monolith](adr/0001-modular-monolith.md)
- [ADR 0002: SQLite with a single-writer actor, DuckDB for analytics](adr/0002-sqlite-writer-actor-duckdb.md)
- [ADR 0003: React frontend, Rust in the browser through WASM](adr/0003-frontend-react-plus-wasm.md)

## Conventions
- **IDs** are ULIDs wrapped in newtypes (`UserId`, `PostId` …), stored as `TEXT`. They sort by time, so they double as pagination cursors.
- **Timestamps** are stored as `INTEGER` milliseconds since the Unix epoch, in UTC.
- **Tables** are created with `STRICT`; foreign keys are enforced.
- **Pagination** is keyset (cursor) based everywhere; never `OFFSET`.
- **Errors**: every API error is returned as `{"error": {"code": "not_found", "message": "..."}}`.
- **Side effects** (notifications, counters, indexing) go through the `outbox_events` table in the same transaction as the write that caused them.
