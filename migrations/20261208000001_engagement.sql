-- Likes, reposts, quote posts and bookmarks, with counters stored on posts.

-- Counters are stored (not counted on every read) and kept exact by updating
-- them in the same transaction as the row that changes them.
ALTER TABLE posts ADD COLUMN reply_count  INTEGER NOT NULL DEFAULT 0;
ALTER TABLE posts ADD COLUMN like_count   INTEGER NOT NULL DEFAULT 0;
ALTER TABLE posts ADD COLUMN repost_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE posts ADD COLUMN quote_count  INTEGER NOT NULL DEFAULT 0;
-- The post this one quotes (shown embedded inside it).
ALTER TABLE posts ADD COLUMN quote_of_id  TEXT REFERENCES posts (id) ON DELETE SET NULL;

UPDATE posts SET reply_count =
    (SELECT COUNT(*) FROM posts r WHERE r.reply_to_id = posts.id AND r.deleted_at IS NULL);

CREATE INDEX idx_posts_quote_of ON posts (quote_of_id) WHERE quote_of_id IS NOT NULL;

-- Each table has a ULID `id`, so "newest first" lists (a profile's likes,
-- your bookmarks, reposts in a feed) can page with a plain keyset cursor.

CREATE TABLE likes (
    id         TEXT    NOT NULL UNIQUE,
    user_id    TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    post_id    TEXT    NOT NULL REFERENCES posts (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, post_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_likes_user ON likes (user_id, id DESC);
CREATE INDEX idx_likes_post ON likes (post_id);

CREATE TABLE reposts (
    id         TEXT    NOT NULL UNIQUE,
    user_id    TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    post_id    TEXT    NOT NULL REFERENCES posts (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, post_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_reposts_user ON reposts (user_id, id DESC);
CREATE INDEX idx_reposts_post ON reposts (post_id);

-- Private: only the owner ever sees their bookmarks, so there's no counter.
CREATE TABLE bookmarks (
    id         TEXT    NOT NULL UNIQUE,
    user_id    TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    post_id    TEXT    NOT NULL REFERENCES posts (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, post_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_bookmarks_user ON bookmarks (user_id, id DESC);
