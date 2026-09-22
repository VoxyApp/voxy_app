CREATE TABLE users (
    id          UUID PRIMARY KEY,
    tenant_id   INT NOT NULL REFERENCES tenants(id),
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
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at  TIMESTAMPTZ,
    deleted_by  UUID
);

-- One active username per tenant
CREATE UNIQUE INDEX idx_users_tenant_username_active
    ON users (tenant_id, username)
    WHERE NOT is_deleted;

-- Fast lookup by id (global)
CREATE INDEX idx_users_id ON users (id);

-- GIN for role / email queries
CREATE INDEX idx_users_roles ON users USING GIN (roles);
CREATE INDEX idx_users_emails ON users USING GIN (emails);
