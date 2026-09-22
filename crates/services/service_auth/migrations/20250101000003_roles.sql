CREATE TABLE roles (
    tenant_id   INT NOT NULL REFERENCES tenants(id),
    title       TEXT NOT NULL,
    description TEXT,
    perms       BYTEA NOT NULL DEFAULT '\x00000000000000000000000000000000',
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, title)
);
