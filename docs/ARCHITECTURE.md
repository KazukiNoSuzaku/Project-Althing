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
| `realtime` | In-memory hub: one broadcast channel per online user, shared by their open tabs; presence | — |
| `api` | Axum routers, auth and sessions, extractors, request and response types (exported to TypeScript), error mapping, middleware, WebSocket endpoint, outbox dispatcher | `domain`, `storage`, `media`, `realtime` |
| `server` | Configuration, logging, wiring everything together, background jobs, shutdown | all |
| `wasm` | The `media` crate's decode and crop code compiled to WebAssembly for the browser (without the native WebP encoder) | `media` |
| `seed` | `althing-seed`: generates a large dataset with a power-law social graph | `api`, `storage` |
| *(later)* `search`, `analytics` | See [ROADMAP](ROADMAP.md) | |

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

## Events, notifications and real-time

```
request ──► writer transaction: change + outbox_events row ──commit──► commit signal
                                                                         │
outbox dispatcher ◄──────────────────────────────────────────────────────┘
  for each event, in one transaction: claim it (processed_at) + write notifications
  then push to whoever is online:
    hub.send(user, json) ──► broadcast channel ──► each open tab's WebSocket
```

- **Exactly once.** The dispatcher marks an event processed in the same
  transaction as its effects, so a crash or retry never notifies twice. An
  event that fails is retried (up to 5 attempts, with the error recorded).
- **Woken, not polling.** The writer actor signals after every commit; the
  dispatcher also runs every 5 s to retry failures.
- **Grouped notifications.** Activity on the same thing joins the
  recipient's *unread* group ("Ada and 12 others liked your post"); once
  read, the next activity starts a new group. A person is counted once per
  thing (unlike and like again doesn't re-notify). Blocked accounts are
  filtered out when reading, and deleting a post deletes its notifications.
- **New posts.** When someone posts, only their followers who are online are
  looked up (`followers ∩ online users`), so a post by an account with 40,000
  followers costs no more than one with 40. The client shows a "New posts"
  pill rather than moving the feed under the reader.
- **Nothing is lost while disconnected.** The hub keeps no history. The
  client reconnects with backoff and sends the last `cursor` it received;
  the first message (`hello`) carries the current unread count and the posts
  it missed. A connection that falls behind is told to `resync`.

## Authentication and security
- **Passwords:** Argon2id with the OWASP-recommended parameters, hashed on Tokio's blocking pool. Logging in to an unknown account still runs a full hash, so response timing doesn't reveal which usernames exist.
- **Sessions:** a random 256-bit token in an `HttpOnly`, `SameSite=Lax` cookie (`Secure` outside local development). The database stores only the token's SHA-256 hash. Sessions last 30 days; an hourly job deletes expired ones.
- **CSRF:** every request that changes data must carry the `X-Althing-CSRF` header. A page on another site can't add custom headers to a cross-origin request without a CORS preflight, which this server never approves.
- **WebSockets:** the handshake must come from the same origin (`Origin` must match `Host`), because the cookie is sent with it and CORS doesn't apply (cross-site WebSocket hijacking). It needs a session, like any other authenticated request.
- **Uploads:** the file type is detected from the bytes, decoding has dimension and memory limits, and every image is re-encoded to WebP, which strips metadata. Uploaded files are served under `/media` with names that can't collide and long-lived caching.
- **Validation:** every input is parsed into a domain type (`Username`, `Email`, `Bio` …). All invalid fields are reported together, so a form can highlight each one.
- *Planned (Phase 8):* rate limiting for login and sign-up.
