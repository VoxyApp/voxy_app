CREATE TABLE sessions (
    id              UUID PRIMARY KEY,
    tenant_id       INT NOT NULL REFERENCES tenants(id),
    user_id         UUID,
    client_id       UUID NOT NULL,
    refresh_hash    BYTEA NOT NULL,
    region          SMALLINT NOT NULL DEFAULT 0,
    trust_level     SMALLINT NOT NULL DEFAULT 100,
    flags           INT NOT NULL DEFAULT 0,
    perms           BYTEA NOT NULL DEFAULT '\x00000000000000000000000000000000',
    ip_address      TEXT,
    user_agent      TEXT,
    rotation_count  INT NOT NULL DEFAULT 0,
    is_revoked      BOOLEAN NOT NULL DEFAULT FALSE,
    expires_at      TIMESTAMPTZ NOT NULL,
    last_activity   TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_sessions_user_id   ON sessions (user_id);
CREATE INDEX idx_sessions_client_id ON sessions (client_id);
CREATE INDEX idx_sessions_active    ON sessions (expires_at) WHERE NOT is_revoked;
