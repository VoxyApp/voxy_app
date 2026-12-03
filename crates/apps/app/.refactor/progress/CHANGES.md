# Изменения implementation-среза

Дата: 2026-12-04.

## Реализовано

### 1. Media lifecycle safety

Files:

- `src/media/controller.rs`
- `src/media/connection.rs`
- `Cargo.toml` / `Cargo.lock`

Согласно [MESSAGE_STORAGE_PLAN.md:125–160](../this/MESSAGE_STORAGE_PLAN.md#L125) и media lifecycle section [REFACTOR_PLAN.md:35–38](../this/REFACTOR_PLAN.md#L35):

- tokio mpsc controller queues заменены на bounded crossfire async queues;
- full queue сохраняет pending disable/enable и retry выполняется из `poll()`;
- stop сохраняется перед следующим start при полном command queue;
- generation tokens не позволяют поздним Ready/Failed resurrect старый pipeline;
- stop очищает pending video streams;
- closed command/update channels переводят requests/status в безопасное состояние;
- controller drop aborts worker;
- malformed media URL возвращает `Error::Io(InvalidInput)`, production `unwrap()` убран;
- добавлены device-free lifecycle tests.

Ограничение: abort не прерывает произвольный синхронный blocking call внутри уже выполняемого worker до возврата управления runtime; это отдельно отмечено в agent validation.

### 2. Message view correctness for shared records and ten panes

Files:

- `src/voxy_ui/messages.rs`
- `src/voxy_ui/data_manager/store/message_view.rs`
- `src/voxy_ui/data_manager/tests.rs`

Согласно [MESSAGE_STORAGE_PLAN.md:5–51](../this/MESSAGE_STORAGE_PLAN.md#L5) и [MESSAGE_STORAGE_PLAN.md:238–252](../this/MESSAGE_STORAGE_PLAN.md#L238):

- `HeightCache::invalidate(id)` удаляет только устаревшее измерение и корректирует sum;
- message update инвалидирует высоту во всех view той же conversation перед обновлением window;
- тестирует 10 views одной conversation;
- тестирует shared `Arc` record identity и независимый window state;
- тестирует immutable old snapshot после edit;
- тестирует, что все 10 views получают новую message revision и повторное измерение.

Это не реализует ещё L1/L2/L3 manager: текущий DataManager и `Master` пока остаются рабочим owner до отдельной migration boundary.

### 3. Existing one-to-many bus overflow policy

Files:

- `crates/libs/lib_bus/src/kind.rs`
- `crates/libs/lib_bus/src/lib.rs`
- `crates/libs/lib_bus/src/publisher.rs`

Согласно пользовательскому требованию переиспользовать bus и [MESSAGE_STORAGE_PLAN.md:125–160](../this/MESSAGE_STORAGE_PLAN.md#L125):

- добавлен `OverflowPolicy::{Block, DropNewest, Disconnect}`;
- default `Block` сохраняет прежнюю lossless/backpressure semantics;
- `DropNewest` не удаляет subscriber и сохраняет buffered event;
- `Disconnect` удаляет lagging subscriber при Full;
- closed receiver автоматически удаляется из publisher;
- publisher продолжает работать для остальных subscribers;
- payload в тестах использует `Arc`, проверяя shared ownership без deep clone;
- добавлены 4 unit tests.

Пока message storage не подключён к этой шине. Это намеренно: сначала зафиксирована политика, затем отдельным шагом будет adapter `MessageStore` → publisher, чтобы не смешивать bus API migration и L2/L3 persistence.

## Не реализовано в этом срезе

- L1 `MessageStore` как отдельный production owner;
- L2 SQLite adapter из `three_layer`;
- L3 QUIC history stream;
- request dedup/cursors/revisions для storage;
- 10-pane UI migration (тесты готовят контракт, но текущий UI ещё использует существующий DataManager);
- durable outbox;
- устранение `app ↔ screens` module cycle;
- secondary UI allocations/search/geometry optimizations;
- CRDT/OT и collaboration activities.

Причина: это существенные изменения ownership/protocol и требуют отдельных contract tests до миграции. Источник порядка: [MESSAGE_STORAGE_PLAN.md:197–215](../this/MESSAGE_STORAGE_PLAN.md#L197).

## Инструментальные скрипты журнала

`extend_bus.py` и `test_bus.py` — одноразовые scripts, которыми применялся patch/tests для `lib_bus`. Они сохранены в progress как traceability artifacts; production code находится только в перечисленных Rust/Cargo files.
