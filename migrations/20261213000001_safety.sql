-- Phase 8: safety controls, and idempotent posting for the offline queue.

-- Muting hides someone's posts from your feeds and their activity from
-- your notifications, without them knowing (unlike a block, nothing changes
-- for them).
CREATE TABLE mutes (
    muter_id   TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    muted_id   TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (muter_id, muted_id),
    CHECK (muter_id <> muted_id)
) STRICT, WITHOUT ROWID;

-- Words and phrases whose posts are hidden from your feeds (normalized:
-- lowercase, single spaces, no leading '#').
CREATE TABLE muted_words (
    user_id    TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    word       TEXT    NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, word)
) STRICT, WITHOUT ROWID;

-- Reports of posts and accounts, for moderators. One per reporter and
-- subject: reporting again updates the reason.
CREATE TABLE reports (
    id           TEXT    PRIMARY KEY NOT NULL,          -- ULID
    reporter_id  TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    subject_kind TEXT    NOT NULL CHECK (subject_kind IN ('post', 'user')),
    subject_id   TEXT    NOT NULL,                      -- kept if the subject is deleted
    reason       TEXT    NOT NULL CHECK (reason IN ('spam', 'harassment', 'hate', 'violence',
                                                    'self_harm', 'impersonation', 'other')),
    details      TEXT    NOT NULL DEFAULT '',
    status       TEXT    NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'actioned', 'dismissed')),
    created_at   INTEGER NOT NULL,
    UNIQUE (reporter_id, subject_kind, subject_id)
) STRICT;

-- The moderation queue: open reports, grouped by subject, oldest first.
CREATE INDEX idx_reports_open ON reports (subject_kind, subject_id, created_at) WHERE status = 'open';

-- Who can reply. Set on a conversation's first post; replies copy it so a
-- post row alone says whether it can be answered.
ALTER TABLE posts ADD COLUMN reply_policy TEXT NOT NULL DEFAULT 'everyone'
    CHECK (reply_policy IN ('everyone', 'following', 'mentioned'));

-- A client-chosen ID per publish (the offline queue retries with the same
-- one): a retry of a post that did go through returns it instead of posting
-- it twice.
ALTER TABLE posts ADD COLUMN client_id TEXT;
CREATE UNIQUE INDEX idx_posts_client ON posts (author_id, client_id) WHERE client_id IS NOT NULL;
