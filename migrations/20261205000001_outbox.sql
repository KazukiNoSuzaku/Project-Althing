-- Domain events written in the same transaction as the change that caused them
-- (the transactional outbox pattern). Background workers process pending rows
-- and mark them done; handlers must be idempotent.
CREATE TABLE outbox_events (
    id           TEXT    PRIMARY KEY NOT NULL,          -- EventId (ULID)
    kind         TEXT    NOT NULL,                      -- e.g. 'post.created'
    payload      TEXT    NOT NULL CHECK (json_valid(payload)),
    created_at   INTEGER NOT NULL,                      -- epoch milliseconds, UTC
    processed_at INTEGER,
    attempts     INTEGER NOT NULL DEFAULT 0,
    last_error   TEXT
) STRICT;

CREATE INDEX idx_outbox_pending ON outbox_events (created_at) WHERE processed_at IS NULL;
