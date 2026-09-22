CREATE TABLE clients (
    id                  UUID PRIMARY KEY,
    tenant_id           INT  NOT NULL REFERENCES tenants(id),
    app_name            TEXT NOT NULL,
    description         TEXT,
    base_url            TEXT,
    website_url         TEXT,
    redirect_uris       TEXT[] NOT NULL DEFAULT '{}',
    allowed_subdomains  TEXT[] NOT NULL DEFAULT '{}',
    perms               BYTEA NOT NULL DEFAULT '\x00000000000000000000000000000000',
    secret_hash         TEXT,
    secret_salt         UUID,
    is_private          BOOLEAN NOT NULL DEFAULT FALSE,
    require_consent     BOOLEAN NOT NULL DEFAULT TRUE,
    is_active           BOOLEAN NOT NULL DEFAULT TRUE,
    developer_id        UUID,

    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by          UUID NOT NULL,
    updated_at          TIMESTAMPTZ,           -- NULL = never updated
    updated_by          UUID                   -- NULL = never updated
);

CREATE INDEX idx_clients_tenant_active ON clients (tenant_id, is_active);
CREATE INDEX idx_clients_redirect_uris ON clients USING GIN (redirect_uris);
