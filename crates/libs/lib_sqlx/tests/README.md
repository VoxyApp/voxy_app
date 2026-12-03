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


## Opt-in bound repositories

```rust,ignore
#[derive(Debug, sqlx::FromRow, lib_sqlx::Repo)]
#[table("items")]
#[pk(tenant_id, id)]
#[repo(backend = "sqlite", scoped)]
struct Item { tenant_id: i64, id: i64, name: String }

let mut items = Item::scoped(&pool, authorized_tenant);
let row = items.reborrow().find_by_pk(7).await?;
let mut tx = pool.begin().await?;
{
    let mut items = Item::scoped(&mut *tx, authorized_tenant);
    items.reborrow().delete_by_pk(7).await?;
    let remaining = items.reborrow().count_in_scope().await?;
}
tx.rollback().await?;
```

`ScopedItem` fixes the scope at construction and stores a private executor.
Its operations consume `self`; `reborrow()` creates a short-lived capability
without Clone/Copy on the executor. Only the scope is Copy when reborrowed.
Pass `&mut *connection` for an acquired connection, as with existing CRUD.
Direct transaction references are not SQLx Executors: dereference them first.

Exact supported surface: `find_by_pk`, `exists_by_pk`, `delete_by_pk`,
`find_all_in_scope`, `count_in_scope`, annotated unique/index field lookups,
`insert` (unless partial), and `update` (if SET fields exist). Domain projections
remain supported. New/Update payloads retain the scope field for compatibility;
a mismatched database representation yields `InvalidArgument("scope mismatch")`
before SQL executes. The database scope representation must support equality.
No `_raw`, unscoped `find_all`, filter/order callback, or executor accessor is
exposed. Filters remain available only on the existing raw repository API:
user-supplied SQL callbacks are not a safe capability boundary.

Structural tests inspect generated signatures, private fields, and guards for
both SQLite and default PostgreSQL, including partial/domain models. Runtime
SQLite tests cover equal IDs/names across two tenants, mutation spoof rejection,
repeated reborrows, transaction rollback, pool, and acquired connection use.
The context does not authorize its constructor argument, restrict raw SQL, or
protect against code in the model's own module. Enforce the application module
boundary when giving a context to UI code; do not give UI the raw executor.

Structure: previously callers supplied `(executor, tenant, arguments)` on each
operation. Now callers authorize once and provide `(executor, tenant)` only at
context creation; generated operations delegate to the same checked SQL methods.
The new `generate/scoped.rs` owns this capability boundary and reborrow lifecycle;
there is no second SQL implementation, boxed executor trait, or mechanical module
relocation. No existing modules/call sites are dissolved or changed.


```mermaid
flowchart TD
    A[Before: Caller chooses executor and scope on every call] --> B[Existing checked CRUD]
    C[After: Trusted constructor fixes executor and authorized scope] --> D[Scoped model with private fields]
    D --> E[Short-lived pool or connection reborrow]
    E --> F[Read arguments without scope or guarded mutation payload]
    F --> B
```


### Field names and scope representations

The collector currently equates SQL column names and Rust field names: there is
no `#[column]`/database-column-rename attribute. `#[domain(rename = "...")]`
only changes the domain projection, not lookup method names. The scoped allowlist
uses `column_name`, matching the existing field-method generator. Macro tests
also supply differing Rust/column metadata directly for unique and indexed fields
on both backends, so a future column-rename parser cannot silently drop lookups.

Checked SQLite mutation tests cover numeric domain scopes plus plain `String`,
`Option<String>`, and `Vec<u8>` database fields, whose context/payload scopes
borrow as `&str`, `Option<&str>`, and `&[u8]`. Comparisons do not consume those
borrowed payloads. Scope domain values passed through consuming `AsDb::as_db`
must remain Copy for guard-then-delegate and repeated reborrowing. Non-Copy domain
identities and text/vector-backed `#[db_type]` conversions are not newly supported:
the existing raw read bindings/accessors have limitations for those shapes.
