# S3 — scope-bound repository capability

Предыдущий L1/Executor/backend этап закоммичен по запросу пользователя: `3a7530f`, `refactor(storage): Unify message ownership and support SQLx executors`. Текущий scoped patch не закоммичен автоматически. `.refactor/this` read-only, allowlist не менялся.

## Реализовано

В `crates/libs/lib_sqlx/**` добавлен opt-in `#[repo(scoped)]`, требующий composite PK. `Model::scoped(executor, authorized_scope)` возвращает generated `ScopedModel` с private scope/executor. Методы не принимают scope повторно. Повторное использование pool/connection/transaction через короткий `reborrow()`, без Clone/Copy bound на executor. Только scope должен удовлетворять documented reborrow constraints.

Разрешены scoped lookup by PK, exists, delete, list/count in scope, annotated unique/index lookups, insert/update и domain projection. Не разрешены arbitrary executor accessor, raw/unscoped find_all или filter callback. Исходные checked SQL methods остаются единственной SQL implementation; wrapper делегирует им. Insert/update payload сохраняет scope для совместимости, но mismatch возвращает InvalidArgument до SQL.

Это capability boundary, не авторизация: trusted caller обязан авторизовать tenant при создании контекста. Raw repository API остаётся доступным для совместимости; его нельзя передавать UI как разрешённую поверхность. Rust privacy не ограничивает код в том же модуле модели. Scoped API не является RLS.

Новый `generate/scoped.rs` оправдан отдельной ответственностью: bound capability/reborrow lifecycle; не новый executor framework и не перенос ради lint.

## Review

Parent review нашёл различие field lookup names: generator использует column_name, allowlist сначала использовал rust_name. Исправлено; regression проверяет differing metadata и domain rename. В библиотеке нет нового column-rename атрибута — test не заявляет поддержку такого атрибута.

Добавлены compile/runtime cases borrowed scopes: String/&str, optional String/Option<&str>, bytes/&[u8]. Сравнение guard не создаёт лишние уровни ссылок. Consuming AsDb domain scopes требуют Copy в текущем guard/reborrow design; произвольные owned/nonCopy domain identities этим шагом не поддержаны.

## Проверки

Первичный parent run: SQLite 2 tests и 4 macro tests PASS; логи `step-04-sqlite-tests.txt`, `step-04-macro-tests.txt`; fixture clippy PASS (`step-04-sqlite-clippy.txt`). После review агент повторил:

- `python tests/run_sqlite.py`: 3 tests PASS;
- `python tests/run_sqlite.py clippy`: PASS, warnings denied;
- macro unit suite: 5 tests PASS; 9 старых doctests ignored;
- macro clippy all-targets -D warnings: PASS;
- isolated fixture `cargo check --features postgres`: PASS feature graph, не live PostgreSQL queries;
- `git diff --check`: PASS;
- deslop lib_sqlx frozen allowlist: только existing wide-directory crates/libs/ (лог до review `step-04-deslop.json`).

SQLite tests проверяют read isolation одинаковых IDs/names, insert/update spoof rejection, rollback, повторные transaction reborrows, pool/acquired connection и borrowed scope representations.

## Дальше

Нужно создать L2 message adapter с trusted tenant-bound context, migration/order/revision schema и bounded crossfire IO. Этот patch не подключает БД к UI, не создаёт coordinator/QUIC fetch, не реализует outbox. S1 app changes уже в предыдущем коммите. Feature/backend зависимости и SQLx compile metadata для production adapter согласовать при его подключении, не делать live DB prerequisite для обычного CI.
