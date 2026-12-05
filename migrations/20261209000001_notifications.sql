-- Notifications, grouped: "Ada and 12 others liked your post" is one row here
-- plus one row per person in notification_actors.
--
-- New activity joins the recipient's unread group for the same thing (the
-- same post's likes, or new followers); once the group is read, the next
-- activity starts a new one. Written by the outbox dispatcher, never directly
-- by a request.
CREATE TABLE notifications (
    id           TEXT    PRIMARY KEY NOT NULL,                 -- NotificationId
    recipient_id TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind         TEXT    NOT NULL
                 CHECK (kind IN ('like', 'repost', 'follow', 'reply', 'quote', 'mention')),
    -- like, repost: the recipient's post. reply, quote, mention: the new post.
    -- follow: none.
    post_id      TEXT    REFERENCES posts (id) ON DELETE CASCADE,
    -- What activity is grouped by: 'like:<post id>', 'follow', …
    group_key    TEXT    NOT NULL,
    -- A ULID taken when the group last changed: new activity moves it to the top.
    sort_key     TEXT    NOT NULL,
    updated_at   INTEGER NOT NULL,
    read_at      INTEGER
) STRICT;

CREATE INDEX idx_notifications_list ON notifications (recipient_id, sort_key DESC);
CREATE INDEX idx_notifications_group ON notifications (recipient_id, group_key);
CREATE INDEX idx_notifications_post ON notifications (post_id) WHERE post_id IS NOT NULL;
-- At most one unread group per thing, so new activity always has one place to go.
CREATE UNIQUE INDEX idx_notifications_open_group
    ON notifications (recipient_id, group_key) WHERE read_at IS NULL;

CREATE TABLE notification_actors (
    notification_id TEXT    NOT NULL REFERENCES notifications (id) ON DELETE CASCADE,
    actor_id        TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    sort_key        TEXT    NOT NULL,                     -- ULID: newest first within a group
    created_at      INTEGER NOT NULL,
    PRIMARY KEY (notification_id, actor_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_notification_actors_recent ON notification_actors (notification_id, sort_key DESC);
