CREATE TABLE roles (
    tenant_id   BIGINT NOT NULL REFERENCES tenants(id),
    id          UUID NOT NULL DEFAULT gen_random_uuid(),
    title       TEXT NOT NULL,
    description TEXT,
    perms       BYTEA NOT NULL DEFAULT '\x00000000000000000000000000000000',
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by  UUID NOT NULL,
    updated_at  TIMESTAMPTZ,
    updated_by  UUID,

    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, title)
);

CREATE INDEX idx_roles_tenant_title ON roles (tenant_id, title);

CREATE TRIGGER roles_set_created_at
    BEFORE INSERT ON roles
    FOR EACH ROW
    EXECUTE FUNCTION set_created_at();

CREATE TRIGGER roles_set_updated_at
    BEFORE UPDATE ON roles
    FOR EACH ROW
    EXECUTE FUNCTION set_updated_at();

CREATE TRIGGER roles_protect_created_at
    BEFORE UPDATE ON roles
    FOR EACH ROW
    EXECUTE FUNCTION protect_created_at();

CREATE TRIGGER roles_protect_created_by
    BEFORE UPDATE ON roles
    FOR EACH ROW
    EXECUTE FUNCTION protect_created_by();
