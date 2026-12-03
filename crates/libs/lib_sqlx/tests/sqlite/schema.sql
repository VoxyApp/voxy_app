CREATE TABLE items (
    tenant_id INTEGER NOT NULL,
    id INTEGER NOT NULL,
    name TEXT NOT NULL,
    value INTEGER NOT NULL,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, name)
);
CREATE TABLE generated (id INTEGER PRIMARY KEY NOT NULL, name TEXT NOT NULL);
CREATE TABLE multi (id INTEGER PRIMARY KEY NOT NULL, revision INTEGER NOT NULL DEFAULT 1, name TEXT NOT NULL);

CREATE TABLE text_scopes (tenant_id TEXT NOT NULL, id INTEGER NOT NULL, name TEXT NOT NULL, PRIMARY KEY (tenant_id, id));

CREATE TABLE optional_scopes (tenant_id TEXT , id INTEGER NOT NULL, name TEXT NOT NULL, PRIMARY KEY (tenant_id, id));

CREATE TABLE blob_scopes (tenant_id BLOB NOT NULL, id INTEGER NOT NULL, name TEXT NOT NULL, PRIMARY KEY (tenant_id, id));
