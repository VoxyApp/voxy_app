CREATE TABLE sessions (
    tenant_id       BIGINT NOT NULL REFERENCES tenants(id),
    id              UUID NOT NULL DEFAULT gen_random_uuid(),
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
    updated_at      TIMESTAMPTZ,

    PRIMARY KEY (tenant_id, id)
);

CREATE INDEX idx_sessions_tenant_user
    ON sessions (tenant_id, user_id);

CREATE INDEX idx_sessions_tenant_client
    ON sessions (tenant_id, client_id);

CREATE INDEX idx_sessions_active
    ON sessions (expires_at) WHERE NOT is_revoked;

CREATE TRIGGER sessions_set_created_at
    BEFORE INSERT ON sessions
    FOR EACH ROW
    EXECUTE FUNCTION set_created_at();

CREATE TRIGGER sessions_set_updated_at
    BEFORE UPDATE ON sessions
    FOR EACH ROW
    EXECUTE FUNCTION set_updated_at();

CREATE TRIGGER sessions_protect_created_at
    BEFORE UPDATE ON sessions
    FOR EACH ROW
    EXECUTE FUNCTION protect_created_at();
