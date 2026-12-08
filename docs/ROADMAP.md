# Althing Roadmap

Althing is built in ten phases. Each phase ends with something that runs and can be demoed.
If time runs short, cut work from Phase 7 onward: Phases 0–6 already make a complete app.

Legend: `[x]` done · `[~]` written, not yet verified · `[ ]` not started

---

## Phase 0: Foundations
Goal: a running Rust server and React app shell, with the infrastructure every later phase depends on.

**Backend**
- [x] Cargo workspace (`domain`, `storage`, `api`, `server` crates), shared lints, pinned toolchain
- [x] Configuration from environment variables / `.env`
- [x] Structured logging with `tracing` (pretty in development, JSON in production)
- [x] SQLite: WAL mode, pragmas, read pool
- [x] **Single-writer actor**: one Tokio task owns the only write connection; callers send transactions over a channel
- [x] Embedded migrations (`sqlx::migrate!`) and the `outbox_events` table
- [x] Newtype IDs (ULID-based) in the domain crate
- [x] One API error type with a consistent JSON error format
- [x] Tower middleware: request ID, tracing spans, compression
- [x] `GET /api/v1/health`
- [x] Serving the built frontend, with fallback to `index.html` for client-side routes
- [x] Graceful shutdown (stop accepting requests → let in-flight requests finish → flush the writer)
- [x] Tests: writer actor serializes concurrent writes; health endpoint integration test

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
- [x] CI: `fmt`, `clippy`, tests, frontend type check and build

## Phase 1: Identity and profiles
- [x] `users`, `sessions` migrations
- [x] Domain types: `Username`, `Email`, `DisplayName`, `Bio`, `Location`, `Website`, `Password` (validated on construction; `Password` is redacted in logs)
- [x] Argon2id password hashing (run on `spawn_blocking`), with timing protection for unknown accounts
- [x] Sign up, log in (username or email), log out with HttpOnly session cookies; `AuthUser` extractor
- [x] CSRF protection for requests that change data
- [x] `GET /users/{username}`, `PATCH /users/me`, live username availability check
- [x] Media crate: avatar and banner upload (file type from bytes, EXIF orientation, re-encode to WebP); old files deleted on replace
- [x] WASM crate: crop, resize and compress images in the browser, using the same Rust code as the server
- [x] UI: sign-up and log-in with inline validation, password strength, show/hide password; profile page; edit-profile dialog with photo cropper and unsaved-changes guard; account menu
- [x] `ts-rs` generates the frontend's TypeScript types from the API's Rust types; CI fails if they're stale
- [x] Hourly cleanup of expired sessions

## Phase 2: Posts and the social graph
- [x] `posts`, `media`, `follows`, `blocks`, `mentions` migrations
- [x] Create, read, delete posts; replies; threads (chains of posts). Deleted posts with replies stay as tombstones
- [x] Image posts: up to 4 images, alt text, blurhash, two WebP size variants; large photos are shrunk in the browser by the WASM module first
- [x] Follow, unfollow, block; follower and following lists (keyset pagination)
- [x] Profile timeline (Posts, Replies, Media tabs)
- [x] UI: composer (character counter, image tray with drag/paste, alt text, thread builder), post card, post page with conversation and replies
- [x] Interim feeds until Phase 3: "For you" shows the latest posts, "Following" is a chronological pull query

## Phase 3: Feeds and engagement
- [x] Following feed: fan-out on read, keyset pagination
- [x] Likes, reposts, quote posts, bookmarks; stored counters updated in the same transaction
- [x] Rust seed generator (~50k users, ~1M posts, follower counts following a power law)
- [x] UI: infinite scroll, optimistic like/repost/bookmark, double-tap to like, lightbox, share sheet

## Phase 4: Real-time
- [x] Outbox dispatcher worker; idempotent handlers
- [x] Notifications (grouped), WebSocket hub, reconnect with catch-up cursor
- [x] "New posts" pill on the home feed; live notification badge
- [x] UI: notifications page with filter tabs, toasts

## Phase 5: Messages
- [x] Conversations (one-to-one and group), messages, reactions, read receipts
- [x] Typing indicators and online status (in memory only)
- [x] UI: inbox, chat view with virtualized list, message requests

## Phase 6: Discovery
- [x] Tantivy search crate (posts, users, hashtags; autocomplete, typo tolerance)
- [x] Hashtag extraction; @mention and #hashtag autocomplete in the composer
- [x] DuckDB analytics crate: Parquet export, trending hashtags, suggested accounts
- [x] UI: Explore page, search as you type, trends in the right rail

## Phase 7: For You and Stories
- [x] Ranking pipeline: gather candidates → score → diversify; interest signals from DuckDB
- [x] Stories: 24-hour expiry task, viewer lists, full-screen viewer UI
- [x] Criterion benchmarks of ranking; comparison of fan-out on read and fan-out on write ([BENCHMARKS.md](BENCHMARKS.md))

## Phase 8: Polish
- [x] Keyboard shortcuts, accessibility audit (axe: no violations on the main screens, light and dark), focus management
- [x] Installable PWA, offline feed cache, queue for posts written offline
- [x] Safety: mute users, mute words, reports, controls on who can reply
- [x] Rate limiting on login, sign-up and posting
- [x] Animations (shared-element transitions, spring animation on like), undo send, drafts, link previews (with SSRF protection)

## Phase 9: Proof and delivery
- [ ] Load tests (k6 or goose), benchmark write-up
- [ ] Embed the frontend in the binary (`rust-embed`) → deliver as a single binary
- [ ] Docker image, demo script, final architecture decision records and diagrams
