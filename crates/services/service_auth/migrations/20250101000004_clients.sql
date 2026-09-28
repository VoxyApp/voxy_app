CREATE TABLE clients (
    tenant_id           BIGINT NOT NULL REFERENCES tenants(id),
    id                  UUID NOT NULL DEFAULT gen_random_uuid(),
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
    updated_at          TIMESTAMPTZ,
    updated_by          UUID,

    PRIMARY KEY (tenant_id, id)
);

CREATE INDEX idx_clients_tenant_active
    ON clients (tenant_id, is_active);

CREATE INDEX idx_clients_tenant_redirect_uris
    ON clients USING GIN (tenant_id, redirect_uris);

CREATE TRIGGER clients_set_created_at
    BEFORE INSERT ON clients
    FOR EACH ROW
    EXECUTE FUNCTION set_created_at();

CREATE TRIGGER clients_set_updated_at
    BEFORE UPDATE ON clients
    FOR EACH ROW
    EXECUTE FUNCTION set_updated_at();

CREATE TRIGGER clients_protect_created_at
    BEFORE UPDATE ON clients
    FOR EACH ROW
    EXECUTE FUNCTION protect_created_at();

CREATE TRIGGER clients_protect_created_by
    BEFORE UPDATE ON clients
    FOR EACH ROW
    EXECUTE FUNCTION protect_created_by();
