# Althing Roadmap

Althing is built in ten phases. Each phase ends with something that runs and can be demoed.
If time runs short, cut work from Phase 7 onward: Phases 0–6 already make a complete app.

Legend: `[x]` done · `[~]` written, not yet verified · `[ ]` not started

---

## Phase 0: Foundations
Goal: a running Rust server and React app shell, with the infrastructure every later phase depends on.

**Backend**
- [~] Cargo workspace (`domain`, `storage`, `api`, `server` crates), shared lints, pinned toolchain
- [~] Configuration from environment variables / `.env`
- [~] Structured logging with `tracing` (pretty in development, JSON in production)
- [~] SQLite: WAL mode, pragmas, read pool
- [~] **Single-writer actor**: one Tokio task owns the only write connection; callers send transactions over a channel
- [~] Embedded migrations (`sqlx::migrate!`) and the `outbox_events` table
- [~] Newtype IDs (ULID-based) in the domain crate
- [~] One API error type with a consistent JSON error format
- [~] Tower middleware: request ID, tracing spans, compression
- [~] `GET /api/v1/health`
- [~] Serving the built frontend, with fallback to `index.html` for client-side routes
- [~] Graceful shutdown (stop accepting requests → let in-flight requests finish → flush the writer)
- [~] Tests: writer actor serializes concurrent writes; health endpoint integration test

**Frontend**
- [x] Vite + React + TypeScript + Tailwind v4
- [x] Design tokens (color, radius, motion) with light, dark and system themes
- [x] Responsive app shell: left navigation (desktop), bottom tab bar (mobile), right rail (wide screens)
- [x] Routing for every main screen (placeholder pages)
- [x] TanStack Query set up; typed API client
- [x] Skeleton loader components; reduced-motion support
- [x] Settings page with a theme switcher

**Project**
- [x] Roadmap, architecture overview, architecture decision records
- [~] CI: `fmt`, `clippy`, tests, frontend type check and build

## Phase 1: Identity and profiles
- [ ] `users`, `sessions` migrations
- [ ] Domain types: `Username`, `Email`, `DisplayName`, `Bio` (validated on construction)
- [ ] Argon2id password hashing (run on `spawn_blocking`)
- [ ] Sign up, log in, log out with HttpOnly session cookies; `AuthUser` extractor
- [ ] CSRF protection for requests that change data
- [ ] `GET /users/{username}`, `PATCH /users/me`
- [ ] Media crate v1: avatar and banner upload (check file type from its bytes, re-encode to WebP)
- [ ] WASM crate v1: crop and compress images in the browser
- [ ] UI: sign-up and log-in flows with inline validation, profile page header, edit-profile dialog with live preview
- [ ] `ts-rs` generates TypeScript types from the API's Rust types

## Phase 2: Posts and the social graph
- [ ] `posts`, `post_media`, `follows`, `blocks`, `mentions` migrations
- [ ] Create, read, delete posts; replies; threads (chains of posts)
- [ ] Image posts: up to 4 images, alt text, blurhash, size variants
- [ ] Follow, unfollow, block; follower and following lists
- [ ] Profile timeline (Posts, Replies, Media tabs)
- [ ] UI: composer (character counter, image tray, thread builder), post card, post detail with threaded replies

## Phase 3: Feeds and engagement
- [ ] Following feed: fan-out on read, keyset pagination
- [ ] Likes, reposts, quote posts, bookmarks; stored counters updated in the same transaction
- [ ] Rust seed generator (~50k users, ~1M posts, follower counts following a power law)
- [ ] UI: infinite scroll, optimistic like/repost/bookmark, double-tap to like, lightbox, share sheet

## Phase 4: Real-time
- [ ] Outbox dispatcher worker; idempotent handlers
- [ ] Notifications (grouped), WebSocket hub, reconnect with catch-up cursor
- [ ] "New posts" pill on the home feed; live notification badge
- [ ] UI: notifications page with filter tabs, toasts

## Phase 5: Messages
- [ ] Conversations (one-to-one and group), messages, reactions, read receipts
- [ ] Typing indicators and online status (in memory only)
- [ ] UI: inbox, chat view with virtualized list, message requests

## Phase 6: Discovery
- [ ] Tantivy search crate (posts, users, hashtags; autocomplete, typo tolerance)
- [ ] Hashtag extraction; @mention and #hashtag autocomplete in the composer
- [ ] DuckDB analytics crate: Parquet export, trending hashtags, suggested accounts
- [ ] UI: Explore page, search as you type, trends in the right rail

## Phase 7: For You and Stories
- [ ] Ranking pipeline: gather candidates → score → diversify; interest signals from DuckDB
- [ ] Stories: 24-hour expiry task, viewer lists, full-screen viewer UI
- [ ] Criterion benchmarks of ranking; comparison of fan-out on read and fan-out on write

## Phase 8: Polish
- [ ] Keyboard shortcuts, accessibility audit (axe), focus management
- [ ] Installable PWA, offline feed cache, queue for posts written offline
- [ ] Safety: mute users, mute words, reports, controls on who can reply
- [ ] Animations (shared-element transitions, spring animation on like), undo send, drafts, link previews (with SSRF protection)

## Phase 9: Proof and delivery
- [ ] Load tests (k6 or goose), benchmark write-up
- [ ] Embed the frontend in the binary (`rust-embed`) → deliver as a single binary
- [ ] Docker image, demo script, final architecture decision records and diagrams
