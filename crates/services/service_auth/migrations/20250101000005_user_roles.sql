CREATE TABLE user_roles (
    tenant_id  BIGINT NOT NULL,
    user_id    UUID   NOT NULL,
    role_id    UUID   NOT NULL,

    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by UUID NOT NULL,
    updated_at TIMESTAMPTZ,
    updated_by UUID,

    PRIMARY KEY (tenant_id, user_id, role_id),

    FOREIGN KEY (tenant_id, user_id)
        REFERENCES users (tenant_id, id)
        ON DELETE CASCADE,

    FOREIGN KEY (tenant_id, role_id)
        REFERENCES roles (tenant_id, id)
        ON DELETE CASCADE
);

CREATE INDEX idx_user_roles_by_role
    ON user_roles (tenant_id, role_id);

CREATE TRIGGER user_roles_set_created_at
    BEFORE INSERT ON user_roles
    FOR EACH ROW
    EXECUTE FUNCTION set_created_at();

CREATE TRIGGER user_roles_set_updated_at
    BEFORE UPDATE ON user_roles
    FOR EACH ROW
    EXECUTE FUNCTION set_updated_at();

CREATE TRIGGER user_roles_protect_created_at
    BEFORE UPDATE ON user_roles
    FOR EACH ROW
    EXECUTE FUNCTION protect_created_at();

CREATE TRIGGER user_roles_protect_created_by
    BEFORE UPDATE ON user_roles
    FOR EACH ROW
    EXECUTE FUNCTION protect_created_by();
