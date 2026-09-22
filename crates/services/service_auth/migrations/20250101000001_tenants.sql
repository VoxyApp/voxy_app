CREATE TABLE tenants (
    id         SERIAL PRIMARY KEY,
    subdomain  TEXT NOT NULL UNIQUE,
    name       TEXT NOT NULL,
    owner_id   UUID,
    is_deleted BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Platform tenant with id=0
INSERT INTO tenants (id, subdomain, name)
VALUES (0, '', 'Platform')
ON CONFLICT (id) DO NOTHING;

-- Advance sequence so future inserts don't collide with 0
SELECT setval('tenants_id_seq', GREATEST((SELECT MAX(id) FROM tenants), 1));

CREATE INDEX idx_tenants_subdomain ON tenants (subdomain) WHERE NOT is_deleted;
