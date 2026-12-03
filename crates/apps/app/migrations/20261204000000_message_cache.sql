CREATE TABLE messages (
    scope BLOB NOT NULL,
    kind INTEGER NOT NULL,
    server_id INTEGER NOT NULL,
    channel_id INTEGER NOT NULL,
    message_id BLOB NOT NULL,
    sequence INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    tombstone INTEGER NOT NULL,
    payload_version INTEGER NOT NULL,
    payload BLOB NOT NULL,
    PRIMARY KEY (scope, kind, server_id, channel_id, message_id)
);
CREATE INDEX messages_page ON messages(scope, kind, server_id, channel_id, sequence, message_id);
