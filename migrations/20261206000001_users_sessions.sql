-- Accounts and profiles.
CREATE TABLE users (
    id            TEXT    PRIMARY KEY NOT NULL,              -- UserId (ULID)
    username      TEXT    NOT NULL COLLATE NOCASE UNIQUE,    -- case kept for display, unique ignoring case
    email         TEXT    NOT NULL UNIQUE,                   -- stored lowercase
    password_hash TEXT    NOT NULL,                          -- Argon2id PHC string
    display_name  TEXT    NOT NULL,
    bio           TEXT    NOT NULL DEFAULT '',
    location      TEXT    NOT NULL DEFAULT '',
    website       TEXT    NOT NULL DEFAULT '',
    avatar_path   TEXT,                                      -- relative to the media dir
    banner_path   TEXT,
    created_at    INTEGER NOT NULL,                          -- epoch ms, UTC
    updated_at    INTEGER NOT NULL
) STRICT;

-- Login sessions. The cookie holds a random token; only its SHA-256 hash is
-- stored, so a leaked database can't be used to hijack sessions.
CREATE TABLE sessions (
    token_hash   TEXT    PRIMARY KEY NOT NULL,
    user_id      TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at   INTEGER NOT NULL,
    expires_at   INTEGER NOT NULL,
    user_agent   TEXT
) STRICT;

CREATE INDEX idx_sessions_user ON sessions (user_id);
CREATE INDEX idx_sessions_expiry ON sessions (expires_at);
