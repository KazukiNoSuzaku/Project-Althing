-- Discovery: hashtags, and a log position for outbox consumers.

-- Every hashtag used, with how many posts carry it (for autocomplete).
CREATE TABLE hashtags (
    tag          TEXT    PRIMARY KEY NOT NULL,   -- lowercase, without '#'
    post_count   INTEGER NOT NULL DEFAULT 0,
    last_used_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- Which posts carry which hashtag. The primary key doubles as the hashtag's
-- timeline: newest first by post ID (a ULID).
CREATE TABLE post_hashtags (
    tag        TEXT    NOT NULL,
    post_id    TEXT    NOT NULL REFERENCES posts (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,                 -- the post's, for analytics
    PRIMARY KEY (tag, post_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_post_hashtags_post ON post_hashtags (post_id);

-- The outbox gets a sequence number: a log position that only grows and is
-- never reused (AUTOINCREMENT), in commit order (there's one writer).
-- Consumers that aren't the notification dispatcher (the search indexer)
-- remember the last `seq` they applied.
CREATE TABLE outbox_events_new (
    seq          INTEGER PRIMARY KEY AUTOINCREMENT,
    id           TEXT    NOT NULL UNIQUE,                -- EventId (ULID)
    kind         TEXT    NOT NULL,
    payload      TEXT    NOT NULL CHECK (json_valid(payload)),
    created_at   INTEGER NOT NULL,
    processed_at INTEGER,
    attempts     INTEGER NOT NULL DEFAULT 0,
    last_error   TEXT
) STRICT;

INSERT INTO outbox_events_new (id, kind, payload, created_at, processed_at, attempts, last_error)
SELECT id, kind, payload, created_at, processed_at, attempts, last_error
FROM outbox_events ORDER BY created_at, id;

DROP TABLE outbox_events;
ALTER TABLE outbox_events_new RENAME TO outbox_events;
CREATE INDEX idx_outbox_pending ON outbox_events (seq) WHERE processed_at IS NULL;

-- How far each log consumer has got. Processed events are only deleted once
-- every consumer is past them, so one that was offline can catch up.
CREATE TABLE outbox_cursors (
    consumer TEXT    PRIMARY KEY NOT NULL,
    seq      INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- One-off jobs that need Rust rather than SQL, run by the server at startup
-- (and marked done). Posts written before this migration need their
-- hashtags extracted.
CREATE TABLE maintenance_tasks (
    name    TEXT    PRIMARY KEY NOT NULL,
    done_at INTEGER
) STRICT, WITHOUT ROWID;

INSERT INTO maintenance_tasks (name) VALUES ('backfill_hashtags');
