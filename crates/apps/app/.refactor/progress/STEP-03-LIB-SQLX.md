# S2 — `lib_sqlx`: Executor и backend-aware macro generation

Дата: 2026-12-04. Исходные документы `.refactor/this` read-only; изменён только журнал progress.

## Цель

Подготовить `lib_sqlx` для L2 local SQLite и server PostgreSQL без передачи `PgPool` внутрь repository methods. Один generated method должен принимать SQLx executor и работать через pool, connection или transaction:

```text
&pool
&mut connection
&mut *transaction
```

Executor отвечает за транспорт/транзакцию, но не за tenant authorization. Scoped API и composite-PK convention остаются отдельным защитным слоем.

## Реализовано

Изменена только область `crates/libs/lib_sqlx/**`:

- `#[repo(backend = "sqlite")]`; default без атрибута — PostgreSQL;
- генераторы find/field-find/insert/update/delete/domain/raw/filter принимают concrete SQLx `Executor` с backend-specific `Database`;
- вызовы через `&Pool`, `&mut Connection` и `&mut *Transaction` покрыты SQLite integration test;
- `Backend` генерирует placeholders и quoted identifiers на этапе expansion: Postgres `$1`, SQLite `?1`; SQL не переписывается произвольным string replace на runtime;
- сохранена compile-time SQLx checking (`query!`, `query_as!`, `query_scalar!`, `QueryBuilder` там, где он уже требовался);
- PostgreSQL остаётся default/full compatibility feature;
- features разделены на `postgres`, `sqlite`, `runtime-tokio`, `tls-rustls`;
- `SqlFilter`/`SqlOrder` обобщены по database type с сохранением PostgreSQL defaults;
- добавлены macro contract tests, SQLite fixture workspace и README;
- исправлен multi-column RETURNING path на checked query и сбор tuple;
- добавлена документация в `lib_sqlx/src/lib.rs` с явным предупреждением: executor не создаёт tenant isolation.

## Тесты

Записи команд:

- `step-03-app-tests.txt`: `cargo test -p app --offline` — **54 passed**;
- `python ../../libs/lib_sqlx/tests/run_sqlite.py` — **1 passed**: pools, connections, transactions, commit/rollback, two tenants with colliding IDs/names, scoped CRUD/filter, domain/raw and RETURNING;
- `python ../../libs/lib_sqlx/tests/run_sqlite.py clippy` — isolated SQLite fixture clippy passed with `-D warnings`; log `step-03-sqlite-clippy.txt`;
- `cargo test --locked --offline --manifest-path ../../libs/lib_sqlx/tests/sqlite/Cargo.toml -p lib_sqlx_macro -p lib_sqlx_core ...` — **3 macro tests passed**, 0 failures;
- `cargo check ... --features postgres` — passed feature graph according to agent validation;
- `git diff --check` — passed (only CRLF warnings);
- `deslop-please lib_sqlx --allow .deslop-please.allow --lang rust --json`: only existing `wide-directory crates/libs/`; no allowlist changes.

## Tenant isolation decision

Current executor abstraction **does not guarantee tenant isolation**. Public unscoped methods (`find_all`, raw methods, direct SQLx re-export) remain for compatibility. Existing scoped convention is:

```text
#[pk(tenant_id, id)]
first PK component = scope
find_all_in_scope / find_filtered / scoped indexed methods
```

For production L2, next boundary must hide raw executor behind a tenant-bound repository/context. It should bind account/tenant at construction, expose only scoped message-cache operations, and not give UI the pool or arbitrary SQL. Add two-tenant tests for every read/update/delete/upsert path. PostgreSQL RLS can be defense in depth for server DB, but it is not a local SQLite guarantee.

## Backend constraints

- `lib_sqlx` SQLx macros compile against one database URL/metadata context per checked repository. Building both PostgreSQL and SQLite checked repositories together requires correct offline metadata/feature setup.
- No live PostgreSQL server test ran; generated PostgreSQL SQL remains compile-time checked by existing design and feature graph, but production PG migrations/queries need CI validation.
- Root workspace `Cargo.lock` was not updated by the isolated fixture; fixture has its own lockfile. If root `app` later depends directly on `lib_sqlx` SQLite feature, update root lockfile intentionally and test feature resolution.
- Existing workspace clippy debt remains outside this patch; isolated fixture clippy is green. `lib_sqlx` package clippy result from agent passed except existing unused `derive_more` manifest warning; no unrelated cleanup performed.

## Next implementation step

Build the L2 persistence adapter on top of this API:

1. Define tenant-bound `MessageRepository`/`TenantExecutor` boundary without exposing arbitrary executor to app UI.
2. Use a single SQLite worker/connection owner and bounded crossfire commands/results.
3. Keep transaction ownership in persistence operation: begin, batch upsert, commit/rollback; UI gets async result event.
4. Store `account_id/tenant_id`, `conversation_id`, server ordering cursor, message revision/tombstone and versioned payload.
5. Test stale responses, duplicate batches, two tenants, account switch, DB failure and queue backpressure.

Do not add `lib_sqlx` dependency to `app` until the adapter contract and tenant-bound API are defined; otherwise the app could gain a convenient but unsafe raw SQL surface.
