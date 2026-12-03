# Validation — критический implementation-срез

Дата: 2026-12-04. Read-only source docs `.refactor/this` не изменялись. Allowlist не менялся. Commits/branches не создавались.

## Результаты

| Команда | Результат |
|---|---|
| `cargo test -p lib_bus --offline --lib` | PASS: 4 tests |
| `cargo test -p lib_bus --offline` | PASS: 4 unit tests, 0 doc tests; `bus-tests.txt` |
| `cargo test -p app --offline --lib` | PASS: 50 tests; `app-tests.txt` |
| `cargo test -p app --offline --features alloc-profiling --lib` | PASS: 51 tests, включая headless allocation report; `app-alloc-tests.txt` |
| `cargo clippy -p app --offline --all-targets -- -D warnings` | FAIL на existing `lib_sqlx_core::as_db(self)` wrong_self_convention; `clippy-app.txt` |
| `cargo clippy -p lib_bus --offline --all-targets -- -D warnings` | FAIL на той же dependency diagnostic |
| `cargo clippy -p lib_bus --offline --all-targets --no-deps -- -D warnings` | FAIL на существующих `_ = response_tx.send(...)` в coordinator.rs:344,386, let_unit_value; `clippy-bus.txt` |
| `deslop-please app --allow .deslop-please.allow --lang rust --json` | Один existing app/screens cycle; `deslop-app.json` |
| `deslop-please lib_bus --allow .deslop-please.allow --lang rust --json` | wide-directory crates/libs (17 directories), вне patch; baseline command/publisher cycle подавлен frozen allowlist |
| `deslop-please --lang rust --json` | Выполнен, workspace debt остаётся; `deslop-workspace.json` |
| `git diff --check` | PASS, только warnings LF/CRLF, без whitespace errors |
| `git diff --name-only -- crates/apps/app/.refactor/this` | Пусто: исходные документы не изменены |

## Новые regression contracts

Bus:

- default policy сохраняет blocking semantics;
- disconnect переполненного subscriber не мешает fast subscriber;
- shared payload identity сохраняется;
- DropNewest сохраняет buffered event и subscription;
- dropped receiver удаляется без остановки publisher.

Messages:

- invalidation одного height не удаляет другие measurements;
- 10 views разделяют Arc payload, но не scroll/window state;
- message edit invalidates cached heights для всех десяти views;
- старый frame snapshot остаётся immutable.

Media:

- Full queue retries enable/disable;
- Stop→Start не теряет disable перед новой generation;
- поздние Ready/Failed не resurrect stopped pipeline;
- closed channels сбрасывают state;
- stop clears pending camera stream;
- controller drop cancels blocked async worker;
- invalid URL returns error before connecting.

## Ограничения

- Linux-only screen test присутствует под cfg, но на Windows не запускался.
- Реальные devices/QUIC и WASM compile checks не выполнялись.
- Feature test подтверждает выполнение allocation-report сценария, но новый release before/after speedup не измерялся; ускорение в процентах не заявляется.
- Шина готова к explicit overflow policy, но message-storage adapter ещё не реализован.
- Полная Definition of Done пока НЕ достигнута: clippy и deslop workspace остаются красными по указанным причинам. Нельзя считать весь архитектурный план выполненным.
