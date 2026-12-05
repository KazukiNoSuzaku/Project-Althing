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
| `media` | Image decoding (format sniffing, size limits, EXIF orientation), cropping, WebP encoding | — |
| `api` | Axum routers, auth and sessions, extractors, request and response types (exported to TypeScript), error mapping, middleware | `domain`, `storage`, `media` |
| `server` | Configuration, logging, wiring everything together, background jobs, shutdown | all |
| `wasm` | The `media` crate's decode and crop code compiled to WebAssembly for the browser (without the native WebP encoder) | `media` |
| *(later)* `search`, `realtime`, `feed`, `analytics`, `worker` | See [ROADMAP](ROADMAP.md) | |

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

## Authentication and security
- **Passwords:** Argon2id with the OWASP-recommended parameters, hashed on Tokio's blocking pool. Logging in to an unknown account still runs a full hash, so response timing doesn't reveal which usernames exist.
- **Sessions:** a random 256-bit token in an `HttpOnly`, `SameSite=Lax` cookie (`Secure` outside local development). The database stores only the token's SHA-256 hash. Sessions last 30 days; an hourly job deletes expired ones.
- **CSRF:** every request that changes data must carry the `X-Althing-CSRF` header. A page on another site can't add custom headers to a cross-origin request without a CORS preflight, which this server never approves.
- **Uploads:** the file type is detected from the bytes, decoding has dimension and memory limits, and every image is re-encoded to WebP, which strips metadata. Uploaded files are served under `/media` with names that can't collide and long-lived caching.
- **Validation:** every input is parsed into a domain type (`Username`, `Email`, `Bio` …). All invalid fields are reported together, so a form can highlight each one.
- *Planned (Phase 8):* rate limiting for login and sign-up.
