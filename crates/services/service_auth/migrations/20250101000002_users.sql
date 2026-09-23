CREATE TABLE users (
    tenant_id   BIGINT NOT NULL REFERENCES tenants(id),
    id          UUID NOT NULL DEFAULT gen_random_uuid(),
    username    TEXT NOT NULL,
    emails      TEXT[] NOT NULL DEFAULT '{}',
    pwd_hash    TEXT,
    pwd_salt    UUID,
    roles       TEXT[] NOT NULL DEFAULT '{}',
    region      SMALLINT NOT NULL DEFAULT 0,
    trust_level SMALLINT NOT NULL DEFAULT 100,
    flags       INT NOT NULL DEFAULT 0,
    is_active   BOOLEAN NOT NULL DEFAULT TRUE,
    is_deleted  BOOLEAN NOT NULL DEFAULT FALSE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ,
    deleted_at  TIMESTAMPTZ,
    deleted_by  UUID,

    PRIMARY KEY (tenant_id, id)
);

CREATE UNIQUE INDEX idx_users_tenant_username_active
    ON users (tenant_id, username)
    WHERE NOT is_deleted;

CREATE INDEX idx_users_tenant_roles
    ON users USING GIN (tenant_id, roles);

CREATE INDEX idx_users_tenant_emails
    ON users USING GIN (tenant_id, emails);

CREATE TRIGGER users_set_updated_at
    BEFORE UPDATE ON users
    FOR EACH ROW
    EXECUTE FUNCTION set_updated_at();

CREATE TRIGGER users_protect_created_at
    BEFORE UPDATE ON users
    FOR EACH ROW
    EXECUTE FUNCTION protect_created_at();
