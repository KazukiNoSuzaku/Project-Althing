-- Direct messages: one-to-one and group conversations.

CREATE TABLE conversations (
    id              TEXT    PRIMARY KEY NOT NULL,          -- ConversationId
    kind            TEXT    NOT NULL CHECK (kind IN ('direct', 'group')),
    -- One-to-one conversations: both user IDs, sorted and joined with ':',
    -- so two people only ever have one conversation. NULL for groups.
    direct_key      TEXT    UNIQUE,
    title           TEXT    NOT NULL DEFAULT '',           -- groups only; '' = unnamed
    created_by      TEXT    REFERENCES users (id) ON DELETE SET NULL,
    created_at      INTEGER NOT NULL,
    -- The newest message: the inbox preview, and unread state
    -- (unread = newer than the member's last_read_id).
    last_message_id TEXT,
    CHECK ((kind = 'direct') = (direct_key IS NOT NULL))
) STRICT;

-- Who is in a conversation, and where they are in it.
CREATE TABLE conversation_members (
    conversation_id TEXT    NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
    user_id         TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- accepted: in their inbox.
    -- request:  started by someone they don't follow; waits in Message requests.
    -- declined: a request they deleted; hidden, and the sender isn't told.
    -- left:     left the group; keeps their name on old messages.
    status          TEXT    NOT NULL CHECK (status IN ('accepted', 'request', 'declined', 'left')),
    -- The newest message they've read: unread state and read receipts.
    last_read_id    TEXT,
    -- A ULID moved forward by every new message: the inbox is ordered by it.
    sort_key        TEXT    NOT NULL,
    joined_at       INTEGER NOT NULL,
    PRIMARY KEY (conversation_id, user_id)
) STRICT, WITHOUT ROWID;

-- The inbox and the requests list: one range scan, newest first.
CREATE INDEX idx_members_inbox ON conversation_members (user_id, status, sort_key DESC);

CREATE TABLE messages (
    id              TEXT    PRIMARY KEY NOT NULL,          -- MessageId (ULID: sorts by time)
    conversation_id TEXT    NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
    sender_id       TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- text: written by the sender. system: "added Bob", "left", … (body is
    -- the text after the sender's name).
    kind            TEXT    NOT NULL DEFAULT 'text' CHECK (kind IN ('text', 'system')),
    body            TEXT    NOT NULL,
    -- The sender's own ID for the message, so a send retried after a dropped
    -- connection returns the original instead of storing it twice.
    client_id       TEXT,
    created_at      INTEGER NOT NULL,
    -- Unsent by the sender: the body is cleared, the place in the chat kept.
    deleted_at      INTEGER
) STRICT;

CREATE INDEX idx_messages_conversation ON messages (conversation_id, id);
CREATE UNIQUE INDEX idx_messages_client ON messages (sender_id, client_id) WHERE client_id IS NOT NULL;

-- One reaction per person per message.
CREATE TABLE message_reactions (
    message_id TEXT    NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    user_id    TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    emoji      TEXT    NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (message_id, user_id)
) STRICT, WITHOUT ROWID;
