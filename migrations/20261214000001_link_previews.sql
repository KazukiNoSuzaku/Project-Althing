-- Phase 8: link previews.

-- The first link in a post (set when it's written; a preview is fetched
-- in the background).
ALTER TABLE posts ADD COLUMN link_url TEXT;
-- Finding recent posts whose link hasn't been fetched yet.
CREATE INDEX idx_posts_links ON posts (id) WHERE link_url IS NOT NULL;

-- What a linked page says about itself, fetched once per URL and shared by
-- every post that links it. A failed fetch is remembered too, so a dead
-- link isn't retried by every post.
CREATE TABLE link_previews (
    url          TEXT    PRIMARY KEY NOT NULL,
    status       TEXT    NOT NULL CHECK (status IN ('ok', 'failed')),
    title        TEXT,
    description  TEXT,
    site_name    TEXT,
    image_path   TEXT,          -- re-encoded copy under media/ (never hotlinked)
    image_width  INTEGER,
    image_height INTEGER,
    fetched_at   INTEGER NOT NULL
) STRICT;
