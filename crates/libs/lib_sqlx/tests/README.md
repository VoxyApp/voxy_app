# Repository contract tests

From `crates/libs/lib_sqlx`:

```text
python tests/run_sqlite.py
python tests/run_sqlite.py clippy
cargo test --offline --manifest-path tests/sqlite/Cargo.toml -p lib_sqlx_macro --target-dir target/sqlite-tests/target
```

The Python runner creates a local SQLite compile schema from `schema.sql` and
sets `DATABASE_URL` for SQLx macros. The runtime test creates a separate in-memory
database. No external server or unchecked SQL macro mode is required. Python's
standard-library sqlite3 and the Rust dependencies must be available locally.
The fixture is a separate Cargo workspace so feature resolution and its lockfile
stay inside this library, without changing the application workspace lockfile.
The checked-in fixture lockfile is derived from the root lock and resolved
locally; it avoids fresh offline resolution of already-locked yanked versions.
Do not execute the runner concurrently: it recreates its compile database.

Tests exercise pool, connection and transaction executors, commit, rollback,
colliding tenant IDs/names, scoped find/update/delete/filter behavior, domain/raw
methods, and one-/multi-column RETURNING. Macro unit tests check backend parsing,
SQL generation, expansion syntax and all emitted executor signatures for both
backends. PostgreSQL SQLx macros remain checked; no live PostgreSQL test is run.

PostgreSQL/default feature compatibility can additionally be checked with:

```text
cargo check --offline --manifest-path tests/sqlite/Cargo.toml --features postgres --target-dir target/sqlite-tests/target
```

That command checks the facade feature graph, not PostgreSQL SQL against a server.
A raw Executor does not confer tenant isolation. Unscoped APIs remain public.
