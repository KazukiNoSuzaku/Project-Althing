-- Stories: photos that are visible for 24 hours.
CREATE TABLE stories (
    id          TEXT    PRIMARY KEY NOT NULL,                          -- StoryId (ULID)
    author_id   TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    image_path  TEXT    NOT NULL,                                      -- relative to the media dir
    width       INTEGER NOT NULL,
    height      INTEGER NOT NULL,
    blurhash    TEXT    NOT NULL,
    caption     TEXT    NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    expires_at  INTEGER NOT NULL
) STRICT;

-- An author's live stories, and the tray (stories of the people you follow).
CREATE INDEX idx_stories_author ON stories (author_id, expires_at);
-- The expiry job: everything past its time.
CREATE INDEX idx_stories_expiry ON stories (expires_at);

-- Who has seen which story (once each). Deleted with the story.
CREATE TABLE story_views (
    story_id  TEXT    NOT NULL REFERENCES stories (id) ON DELETE CASCADE,
    viewer_id TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    viewed_at INTEGER NOT NULL,
    PRIMARY KEY (story_id, viewer_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_story_views_viewer ON story_views (viewer_id, story_id);
