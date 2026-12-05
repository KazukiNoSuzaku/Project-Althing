-- Posts, images, and the social graph.

-- A post, or a reply to one. Threads (a chain someone writes in one go) are
-- ordinary replies to the author's own previous post.
CREATE TABLE posts (
    id          TEXT    PRIMARY KEY NOT NULL,                       -- PostId (ULID, time-ordered)
    author_id   TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    body        TEXT    NOT NULL,
    reply_to_id TEXT    REFERENCES posts (id) ON DELETE SET NULL,   -- direct parent
    root_id     TEXT    NOT NULL,                                   -- top of the conversation (own id if top-level)
    has_media   INTEGER NOT NULL DEFAULT 0 CHECK (has_media IN (0, 1)),
    created_at  INTEGER NOT NULL,
    -- A deleted post that still has replies is kept as a tombstone, so the
    -- conversation under it stays readable. Without replies it's removed.
    deleted_at  INTEGER
) STRICT;

-- Profile timelines and feeds read newest-first by author.
CREATE INDEX idx_posts_author ON posts (author_id, id DESC);
-- Replies under a post.
CREATE INDEX idx_posts_reply_to ON posts (reply_to_id, id);
-- Everything in one conversation.
CREATE INDEX idx_posts_root ON posts (root_id, id);

-- An uploaded image. It's uploaded before the post is written (so the upload
-- runs while the user types) and attached when the post is created. Images
-- never attached are cleaned up after a day.
CREATE TABLE media (
    id          TEXT    PRIMARY KEY NOT NULL,                       -- MediaId
    owner_id    TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    post_id     TEXT    REFERENCES posts (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL DEFAULT 0,                         -- 0–3 within the post
    full_path   TEXT    NOT NULL,                                   -- relative to the media dir
    feed_path   TEXT    NOT NULL,
    width       INTEGER NOT NULL,                                   -- of the full variant
    height      INTEGER NOT NULL,
    blurhash    TEXT    NOT NULL,
    alt         TEXT    NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL
) STRICT;

CREATE INDEX idx_media_post ON media (post_id, position);
CREATE INDEX idx_media_unattached ON media (created_at) WHERE post_id IS NULL;

-- Who follows whom.
CREATE TABLE follows (
    follower_id TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    followee_id TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at  INTEGER NOT NULL,
    PRIMARY KEY (follower_id, followee_id),
    CHECK (follower_id <> followee_id)
) STRICT, WITHOUT ROWID;

-- "Followers" lists and counts.
CREATE INDEX idx_follows_followee ON follows (followee_id, created_at DESC);

-- Blocks hide both people's posts from each other and stop follows and replies.
CREATE TABLE blocks (
    blocker_id  TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    blocked_id  TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at  INTEGER NOT NULL,
    PRIMARY KEY (blocker_id, blocked_id),
    CHECK (blocker_id <> blocked_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_blocks_blocked ON blocks (blocked_id, blocker_id);

-- Users @mentioned in a post (resolved when it's written). Feeds notifications.
CREATE TABLE mentions (
    post_id     TEXT    NOT NULL REFERENCES posts (id) ON DELETE CASCADE,
    user_id     TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    PRIMARY KEY (post_id, user_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_mentions_user ON mentions (user_id, post_id DESC);
