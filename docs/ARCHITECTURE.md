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
  ├─ Realtime hub (a broadcast channel per online user; presence)
  ├─ Tantivy search index, kept current by following the outbox log
  └─ DuckDB analytics over Parquet snapshots (trends, who to follow)
```

## Crates

| Crate | Responsibility | May depend on |
|---|---|---|
| `domain` | Entities, newtype IDs, validated value types, domain events. No I/O. | — |
| `storage` | SQLite connection setup, writer actor, migrations, repositories | `domain` |
| `media` | Image decoding (format sniffing, size limits, EXIF orientation), cropping, WebP encoding | — |
| `realtime` | In-memory hub: one broadcast channel per online user, shared by their open tabs; who is online | — |
| `search` | Tantivy indexes of posts and people; query building (every word, typos, prefixes), ranking, commits that record their outbox position | — |
| `analytics` | In-memory DuckDB loaded from snapshots, Parquet export and reload, trending hashtags, suggested accounts | — |
| `ranking` | The For You ranking pipeline: score candidates, merge duplicates, diversify. Pure: no I/O. | — |
| `unfurl` | Link previews: an SSRF-safe HTTP fetcher and an Open Graph / meta tag reader | — |
| `api` | Axum routers, auth and sessions, extractors, request and response types (exported to TypeScript), error mapping, middleware, WebSocket endpoint, outbox dispatcher, search indexer, analytics snapshots | `domain`, `storage`, `media`, `realtime`, `search`, `analytics`, `ranking`, `unfurl` |
| `server` | Configuration, logging, wiring everything together, background jobs, shutdown | all |
| `wasm` | The `media` crate's decode and crop code compiled to WebAssembly for the browser (without the native WebP encoder) | `media` |
| `seed` | `althing-seed`: generates a large dataset with a power-law social graph | `api`, `storage` |

Dependencies point one way only: `domain` sits at the bottom and depends on nothing.

## Key decisions
- [ADR 0001: Modular monolith](adr/0001-modular-monolith.md)
- [ADR 0002: SQLite with a single-writer actor, DuckDB for analytics](adr/0002-sqlite-writer-actor-duckdb.md)
- [ADR 0003: React frontend, Rust in the browser through WASM](adr/0003-frontend-react-plus-wasm.md)

## Conventions
- **IDs** are ULIDs wrapped in newtypes (`UserId`, `PostId` …), stored as `TEXT`. They sort by time, so they double as pagination cursors.
- **Timestamps** are stored as `INTEGER` milliseconds since the Unix epoch, in UTC.
- **Tables** are created with `STRICT`; foreign keys are enforced.
- **Pagination** is keyset (cursor) based everywhere except search results, which are ranked by relevance and so are paged by offset, capped at 500 deep.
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

## Messages

```
conversations ── conversation_members (status, last_read_id, sort_key) ── users
      └── messages (ULID ids, client_id) ── message_reactions (one per person)
```

- **One-to-one and groups.** A pair of people has exactly one one-to-one
  conversation (a unique key of both IDs, sorted). Groups hold up to 32
  people; renaming, adding people and leaving are written as system messages
  ("Ada added Bob"), so the history explains itself.
- **Message requests.** A conversation started by someone you don't follow
  waits in *Requests*. Accepting (or replying) moves it to the inbox;
  deleting hides it without telling the sender, who keeps seeing it as
  pending. Until you accept, you send no read receipts and show no presence.
- **Inbox in one index scan.** Each member row carries a `sort_key` that every
  new message moves forward, so the inbox is a range scan of
  `(user_id, status, sort_key)`. Unread state is one comparison:
  the conversation's last message ID against the member's `last_read_id`
  (ULIDs sort by time).
- **Read receipts** are each member's `last_read_id`, which only moves forward.
  One-to-one chats show "Seen" under your last message; groups show the
  faces of the people who have read up to each message.
- **Sending is idempotent.** The client sends its own ID for each message.
  Retrying after a dropped connection returns the stored message instead of a
  second copy, so "Try again" is always safe. The message appears at once in
  the sender's chat, and is replaced by the server's copy when it arrives.
- **Pushed straight after commit.** Messages, receipts and reactions are
  pushed to members who are online as soon as the write commits. Unlike
  notifications they don't go through the outbox: no other effect has to
  happen exactly once, and a client that misses a push refetches on
  reconnect.
- **Typing and presence live in memory only.** The WebSocket is two-way:
  clients send `typing` (throttled on both ends), and the server passes it on
  after checking membership. A user is online while they have at least one
  connection. The people they talk to one-to-one are told when that changes,
  with a 5-second grace period before "offline", so a page reload doesn't
  flicker.
- **The chat is virtualized** (TanStack Virtual): only the rows near the
  viewport are rendered. It opens at the newest message and stays pinned
  there while messages arrive, unless the reader has scrolled up, in which
  case a pill offers to jump down. Older pages load above without moving
  what's on screen.

## Discovery: search, hashtags, trends

```
writer transaction ── posts + post_hashtags + hashtags ── outbox_events (seq) ──┐
                                                                               │
search indexer: follow the log by seq ──► Tantivy (posts, people) ◄────────────┘
  commit payload = last seq applied; outbox_cursors['search'] = same, after commit

every 10 min: SQLite ──(keyset pages, DuckDB appender)──► staging tables
              ──swap in one transaction──► DuckDB ──COPY──► data/analytics/*.parquet
              trends computed and cached; suggestions queried on demand
```

- **Hashtags are written with the post.** `post_hashtags (tag, post_id)` is the
  hashtag's timeline (a range scan of the primary key, newest first) and
  `hashtags (tag, post_count)` serves autocomplete by prefix range. Deleting a
  post takes its tags off. The extraction rules live in `domain` and the
  frontend's `RichText` mirrors them: a tag can't follow a letter, `#` or `&`,
  and can't be all digits.
- **The outbox has a log position.** `seq INTEGER PRIMARY KEY AUTOINCREMENT`
  grows in commit order (there's one writer) and is never reused, unlike
  timestamps (clocks go backwards) or IDs (not all are ULIDs). The
  notification dispatcher claims events; the search indexer instead *follows*
  the log, so the two never compete.
- **Indexing is at-least-once, and replays are harmless.** For each event the
  indexer re-reads the row from SQLite and upserts it (or deletes it if it's
  gone), so applying an event twice writes the same document. Each Tantivy
  commit stores the last `seq` it covers; after a restart, indexing resumes
  from there. If the index is missing, damaged or from an older schema, it's
  rebuilt from SQLite (60k posts and 3k people take about 0.6 s), starting
  from the log position read *before* the scan, so writes made during the
  rebuild are replayed afterwards. Processed events are kept until every log
  consumer is past them (`outbox_cursors`).
- **Queries are built for a search box.** Every word must match; each word
  matches exactly (scored highest), with a typo (Levenshtein 1 from 4 letters,
  2 from 8), or, for the word being typed, as a prefix. Posts use English
  stemming; names don't. *Top* multiplies BM25 by a recency decay (half
  weight after about three days); *Latest* sorts by a time fast field. People
  rank by relevance weighted by follower count, and an exact username wins.
- **The database has the last word.** Search returns IDs; the posts and
  profiles are loaded from SQLite with the usual block and deletion checks,
  so a post deleted a moment ago never shows, even before the index catches
  up.
- **Analytics run on a snapshot.** Trends and suggestions scan and aggregate
  whole tables, which is DuckDB's job rather than SQLite's. Every ten minutes
  rows are streamed from SQLite in keyset pages through DuckDB's appender
  into staging tables and swapped in atomically. The snapshot is written as
  Parquet (also a portable export) and loaded at startup.
- **Trends are spikes, not volume.** A tag's last 24 hours are compared with
  its average day over the week before: `(today − usual) / √(usual + 1)`
  (a Poisson z-score). To trend it needs at least 3 posts from at least 2
  people and a score of 2 or more; quiet days fill the list with the week's
  most used tags, marked as not rising.
- **Who to follow is friends of friends.** Accounts followed by the accounts
  you follow, each such path weighted `1 / ln(2 + how many they follow)`
  (Adamic–Adar: a follow from a selective account says more), with the
  most telling one shown as "Followed by …". Popular accounts fill the
  rest. Results come from a snapshot, so the API removes anyone followed
  or blocked since.

## For You

The For You feed is built in three steps when a session starts. A session
starts on the first request without a cursor, or on pull to refresh. The
steps are gather, rank and page.

1. **Gather** about 400 to 1,000 candidates from four sources. Each source is a
   bounded index scan over the last few days.

   | Source | What it finds | Limit |
   | --- | --- | --- |
   | In network | Top-level posts from accounts you follow (3 days) | 400 |
   | Social proof | Posts that accounts you follow liked (2 days) | 300, with how many liked it and who |
   | Popular | The most engaged posts (2 days; 14 days on a quiet instance) | 200 |
   | Topical | Recent posts in your top five hashtags | 30 per tag |

   The popular list is the same for everyone, so it is cached for a minute.
   One query loads features for the merged ID set: counts, media, author and
   hashtags. The same query also drops your own posts, replies, deleted posts,
   posts you have already liked, and authors you have blocked or who have
   blocked you.

2. **Interests** come from the DuckDB snapshot. The snapshot holds 30 days of
   likes, alongside posts, follows and hashtags.
   - **Author affinity** is the share of your likes that went to each author.
   - **Topic weights** count hashtags on posts you liked and on posts you
     wrote. Your own posts count double.

   Both are normalized to 0–1. A new account has no interests yet and simply
   gets the other signals.

3. **Rank** (`crates/ranking`, which has no I/O and runs in about 0.5 ms for
   1,000 candidates; see [BENCHMARKS.md](BENCHMARKS.md)):
   - `quality = (0.5 + ln(1 + likes + 2·reposts + 1.5·replies)) · 0.5^(age / 24h)`
   - `relevance = 1 + 1.2·affinity + 1.0·social + 0.8·topic + 0.6·in_network + 0.15·media`
   - `score = quality × relevance`

   Then a greedy **diversify** pass picks each next post by its score times
   `0.55^k`, where *k* is the number of that author's posts already picked.
   Two rules apply:
   - The same author never appears twice in a row.
   - At most three recommendations appear in a row while followed posts
     remain.

   Each recommendation keeps one **reason**, shown above the post: "Liked by
   @x", "Popular in #tag" or "Popular on Althing".

**Sessions.** Scores change every minute, so a ranked feed has no natural
cursor.
- Each session's 300 ranked IDs are kept in memory for 30 minutes, one session
  per viewer. The cursor is `session:offset`, so scrolling never repeats or
  skips a post.
- Posts are loaded fresh for each page, which drops anything deleted since
  ranking.
- When a client refetches its loaded pages, page 1 starts a new session.
  Within a minute of that, a cursor from the old session continues in the new
  one, so the pages still fit together.
- The web client doesn't refetch For You after posting or deleting. That would
  reshuffle the feed being read.

## Stories

- **Posting.** A story is one photo with an optional caption of up to 200
  characters. It is re-encoded like other uploads: fit within 1,920 px, WebP,
  with a blurhash. It is live for 24 hours, and you can have at most 30 live
  stories.
- **Expiry is enforced twice.** Every read filters `expires_at > now`, so an
  expired story disappears on time. A job runs every minute to delete expired
  rows and their files. Views go with them by `ON DELETE CASCADE`.
- **Tray order.** The tray shows your own stories first, then the people you
  follow. Groups with unseen stories come before groups you've watched, and
  each part is ordered most recent first.
- **Views and blocks.** A view is recorded once per person (`INSERT OR IGNORE`)
  and never for the author. Only the author can list who watched. Blocks hide
  stories in both directions.
- **Viewer.** The client snapshots the groups when the viewer opens, so the
  order doesn't jump while you watch. It marks each story seen as it appears.
  When the viewer closes, the client refetches the tray.

## Authentication and security
- **Passwords:** Argon2id with the OWASP-recommended parameters, hashed on Tokio's blocking pool. Logging in to an unknown account still runs a full hash, so response timing doesn't reveal which usernames exist.
- **Sessions:** a random 256-bit token in an `HttpOnly`, `SameSite=Lax` cookie (`Secure` outside local development). The database stores only the token's SHA-256 hash. Sessions last 30 days; an hourly job deletes expired ones.
- **CSRF:** every request that changes data must carry the `X-Althing-CSRF` header. A page on another site can't add custom headers to a cross-origin request without a CORS preflight, which this server never approves.
- **Private conversations:** anyone who isn't a member gets `404` for a
  conversation and its messages, so they can't tell that it exists. People who
  block each other can't message one-to-one.
- **WebSockets:** the handshake must come from the same origin (`Origin` must match `Host`), because the cookie is sent with it and CORS doesn't apply (cross-site WebSocket hijacking). It needs a session, like any other authenticated request.
- **Uploads:** the file type is detected from the bytes, decoding has dimension and memory limits, and every image is re-encoded to WebP, which strips metadata. Uploaded files are served under `/media` with names that can't collide and long-lived caching.
- **Validation:** every input is parsed into a domain type (`Username`, `Email`, `Bio` …). All invalid fields are reported together, so a form can highlight each one.
- **Rate limits:** in memory, one GCRA cell per key (a single "theoretical arrival time"), so a burst is allowed and then a steady rate. Keys: sign-up per IP; login per IP (every attempt) and per account *from that IP* (failures only, cleared by a successful login, with the account resolved so `alice`, `@alice` and her email are one key). Keying failures on the account alone would let anyone lock its owner out with a few wrong passwords; guessing spread over many addresses is slowed by each address's own limit and by Argon2. Posts, stories, messages and link previews per account; a publish is charged only once it's valid and isn't a `client_id` retry. IPv6 addresses count per /64, since one host usually owns a whole /64. The client address is the socket's, or with `ALTHING_TRUST_PROXY=true` the right-most `X-Forwarded-For` entry (the one the proxy added; the left-most is whatever the client claimed). Over the limit: `429` with `Retry-After`. Limits reset on restart, which is fine for a single server; several servers would need a shared store.
- **Link previews (SSRF):** fetching a URL a user typed is a classic server-side request forgery. See *Safety and link previews* below.

## Safety and link previews

**Muting** hides an account without telling them. Mutes are applied in SQL where a query already filters (Following, Latest, hashtag feeds, For You candidates, search, notifications on creation and on listing, the realtime "new posts" push to followers). **Muted words** can't be expressed as an index lookup, so they're checked per page in Rust by a `WordFilter`: the post and the muted phrase are split into the same lowercase word tokens (apostrophes normalised; a trailing `++` or `#` stays on its word, so "C++" and "C#" aren't "c"), and a phrase matches a run of whole tokens, so "art" doesn't hide "start". A page may come back shorter than asked; its cursor still moves on.

**Who can reply** (`everyone`, `following`, `mentioned`) is set on the conversation's top post and copied to every reply, so checking a reply needs one row. `can_reply` is computed for the viewer in the same query as the post (a join to the root), and the server enforces it on create (`403`).

**Reports** are one row per reporter and subject (a later report replaces the reason); the reporter isn't shown to anyone reported.

**Publishing is idempotent:** the client sends a `client_id` with each publish; a unique index on `(author_id, client_id)` turns a retry after a lost response into "return the posts made the first time". The web outbox relies on this.

**Link previews** come from the first link in a post (the same rule in Rust and TypeScript). Posting never waits: the post stores `link_url`, and a background worker (woken on publish, plus a periodic sweep) fetches pages into a `link_previews` table shared by every post linking the same URL. Failures are remembered and retried after a day, or as soon as a post links the URL after it failed (a composer fetch that timed out shouldn't cost the post its card). One fetch per URL runs at a time: a second request waits and uses the first one's result. The `unfurl` crate's fetcher:

- accepts only `http`/`https` on the default ports, without credentials in the URL;
- resolves names with a resolver that drops every non-public address (loopback, private ranges, link-local including cloud metadata `169.254.169.254`, CGNAT, multicast, IPv4 embedded in IPv6 …), so the address that is checked is the address that is connected to (no DNS-rebinding gap); IP-literal hosts are checked directly;
- follows at most 3 redirects itself, checking each new URL the same way;
- caps time (5 s per request), page size (1 MB, of which only the `<head>` is read) and image size (5 MB), and checks content types;
- never sends cookies and ignores system proxies.

The preview image is downloaded once, decoded with the same limits as uploads and re-encoded to WebP under `/media/previews/`, so readers' browsers never contact the linked site. Tests serve pages from `127.0.0.1` with `allow_private_links`; a test with the real setting checks that loopback, `localhost`, `[::1]` and the metadata address are refused.

## The web app: offline, drafts, undo, keyboard

- **Outbox.** "Post" doesn't call the API directly: it hands the request (with a fresh `client_id`) to an outbox kept in `localStorage`. Each entry waits 5 s so "Undo" can take it back (the text returns to the compose dialog). Offline, entries wait for the connection, across reloads. Network errors, `5xx` and `429` retry with backoff (safe, thanks to `client_id`); any other refusal puts the post back as a draft and says why.
- **Drafts.** The composer saves text, uploaded images and the reply setting as you type, per account and per target (new post, reply to X, quote of X), with the composers inline on a page keeping theirs apart from the dialog's. Closing the dialog keeps the draft; the toast offers to discard it. Uploaded images that are never posted are deleted after a day, so a draft forgets its images after 20 hours (the words stay); otherwise a restored draft could point at a deleted image and fail every time it's sent.
- **Service worker** (`web/public/sw.js`, hand-written): pages are network-first with the app shell as the offline fallback (only an HTML response is saved as the shell, so opening an image in a tab can't replace it); hashed assets and media are cache-first; a short allow-list of API reads (current account, first page of feeds, profiles, posts, notifications) is network-first with the saved copy offline. Writes, the WebSocket and search are never cached. Logging out clears the cached reads.
- **Keyboard.** `j`/`k` move between posts, `l` like, `r` reply, `b` bookmark, `Enter` open, `n` new post, `/` search, `g` then a letter to navigate, `?` for the list. Shortcuts are off while typing or while a dialog is open.
- **Accessibility.** axe (WCAG 2.1 AA and best practices) runs against the main screens in both themes with no violations. After navigating, focus moves to the new page's heading. Dialogs open with `openModal`, which focuses the intended element (Cancel in a confirmation, not the destructive button). Escape in a menu inside a dialog closes only the menu.
- **Motion.** The like heart uses a damped spring (sampled into CSS `linear()`); opening a post from a feed morphs the card into the post page with the View Transitions API. Both are off with `prefers-reduced-motion`.
