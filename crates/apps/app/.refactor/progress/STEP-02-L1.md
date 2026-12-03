# S1 — единый L1 owner

Предыдущие изменения закоммичены по запросу пользователя: `a04e4af` (включая пользовательские изменения collect-metadata.ps1 и progress). Следующий S1 patch пока не закоммичен.

Перед S1 прочитан read-only `.refactor/this/arborist.txt:1–35`: conversation cognitive 311, server columns 243, search 137. Решение: не добавлять IO/coordination branches в render функции; S1 ограничен ownership и borrowed reads. Источник: MESSAGE_STORAGE_PLAN.md:197–215, S1.

## Изменение границы

MessageViewStore теперь private-владелец masters, views, history. ChatStore и ServerItem больше не держат конкурирующие payload maps. Append/edit/prepend координируют shared records, окна и geometry под одним store borrow. Удалены raw mutable master escape/accessors; query consumers получают immutable master refs. Существующие DataManager behavioral methods сохранены. Search читает L1 borrowed, без clone message maps. Новая параллельная storage abstraction не создана.

Tests: chat/channel IDs collision isolation (включая разные servers), ten chat/channel panes shared records and independent geometry, old snapshots after edit, history prepend preserves existing Arcs/order, builder/editor не меняют ключевую identity message, first-append resolves unseeded history, invalid server index rejected.

## Проверка

- `cargo test -p app --offline`: PASS, 54 unit tests + binary/doc targets без тестов. Лог `step-02-tests.txt`.
- `cargo clippy -p app --offline --all-targets -- -D warnings`: FAIL на существующих dependency diagnostics (в том числе vibraudio-core collapse-if/clone-on-copy), лог `step-02-clippy.txt`. Внепланово не исправлялись.
- deslop app frozen allowlist до/после: только исходный app/screens cycle. `step-02-deslop-before.json`, `step-02-deslop-after.json`.
- git diff --check: PASS; LF/CRLF warnings only.
- Agent local-target test build timed out до тестов; затем parent запустил workspace-target command выше, успешно.

S1 ещё сохраняет двухкадровый view pruning, ConvKey.server_idx, mock pagination/ID ordering. Нет L2/L3 IO, storage revisions protocol, eviction/outbox. Эти ограничения нельзя считать решёнными новым ownership.

## Проверка lib_sqlx по вопросу пользователя

Прочитаны соседние файлы: lib_sqlx/Cargo.toml; src/lib.rs (exports); lib_sqlx_core/src/filter.rs; macro/src/generate/methods/find.rs, delete.rs; generate/sql.rs; generate/find_filtered.rs. Выполнен список macro source paths и поиск tenant/SQLite API; полный security audit не выполнялся.

Найдено:

- Текущий Cargo.toml включает sqlx PostgreSQL, runtime-tokio, TLS; SQLite feature нет.
- Generated methods жёстко используют `sqlx::PgPool`; filtered query builder тоже PostgreSQL-specific. Добавления одного sqlite feature недостаточно для Repo derive.
- Для composite PK первая часть является scope по соглашению; `find_all_in_scope`/count и filtered query добавляют predicate. find_filtered требует db_type у first PK.
- При этом generate/methods/find.rs генерирует публичный `find_all(pool)` без scope и raw аналог; generate/sql.rs::select строит SELECT без WHERE. SQLx реэкспортирован, так что arbitrary queries также возможны.
- Поэтому библиотека помогает scoped queries, но по просмотренному коду НЕ гарантирует невозможность unscoped доступа для любого вызывающего кода. SQL compile checking не равно tenant isolation.

Предпочтение для будущего L2: расширить существующий lib_sqlx native SQLite backend и tenant-bound repository/session (account/tenant зафиксирован при создании, pool/query internals не выдаются UI), без подключения Postgres/TLS в native local cache по умолчанию. Scoped SELECT/UPDATE/DELETE/UPSERT + transactions/cursors должны иметь integration tests с двумя tenants и одинаковыми IDs. Для серверного PostgreSQL RLS может быть defense in depth, но это не свойство локального SQLite и наличие такой настройки не проверено.

Альтернатива: оставить L2 adapter на rusqlite и зафиксировать tenant-bound interface на adapter level; это меньше изменений библиотеки, но дублирует часть DB conventions. Driver ещё не выбран и dependencies не менялись. Исходные документы в .refactor/this остаются read-only.
