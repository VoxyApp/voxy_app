USE "auth";

-- Инициализация кастомных типов
CREATE TYPE IF NOT EXISTS userid (
    value uuid
);

CREATE TYPE IF NOT EXISTS clientid (
    value uuid
);

CREATE TYPE IF NOT EXISTS companyid (
    value uuid
);

CREATE TYPE IF NOT EXISTS permmask (
    bits uuid
);

CREATE TYPE IF NOT EXISTS sessionid (
    value uuid
);

CREATE TYPE IF NOT EXISTS tenantid (
    value int
);

CREATE TYPE IF NOT EXISTS sha256hash (
    b1 int,
    b2 int,
    b3 int,
    b4 int,
    b5 int,
    b6 int,
    b7 int,
    b8 int
);
