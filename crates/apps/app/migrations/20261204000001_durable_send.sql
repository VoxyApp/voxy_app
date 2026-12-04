CREATE TABLE pending_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    scope BLOB NOT NULL,
    kind INTEGER NOT NULL,
    server_id INTEGER NOT NULL,
    channel_id INTEGER NOT NULL,
    nonce BLOB NOT NULL,
    payload BLOB NOT NULL CHECK(length(payload) <= 262144),
    error TEXT CHECK(error IS NULL OR length(error) <= 4096),
    UNIQUE(scope, kind, server_id, channel_id, nonce)
);
CREATE INDEX pending_scope_page ON pending_messages(scope, id);
CREATE TABLE message_nonces (
    scope BLOB NOT NULL,
    kind INTEGER NOT NULL,
    server_id INTEGER NOT NULL,
    channel_id INTEGER NOT NULL,
    nonce BLOB NOT NULL,
    message_id BLOB NOT NULL,
    request BLOB NOT NULL CHECK(length(request) <= 262144),
    PRIMARY KEY(scope, kind, server_id, channel_id, nonce)
);
CREATE UNIQUE INDEX server_nonce_identity ON message_nonces(scope, kind, server_id, channel_id, message_id);
