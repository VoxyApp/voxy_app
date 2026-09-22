CREATE TABLE roles (
    tenant_id   INT  NOT NULL REFERENCES tenants(id),
    title       TEXT NOT NULL,
    description TEXT,
    perms       BYTEA NOT NULL DEFAULT '\x00000000000000000000000000000000',

    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by  UUID NOT NULL,
    updated_at  TIMESTAMPTZ,           -- NULL = never updated
    updated_by  UUID,                  -- NULL = never updated

    PRIMARY KEY (tenant_id, title)
);
