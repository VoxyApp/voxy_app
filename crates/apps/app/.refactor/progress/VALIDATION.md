# Validation and evidence index

Updated 2026-12-04 with parent-reported completed checks and recorded smoke evidence. This documentation pass did not rerun Cargo or smoke. Full native and WASM checks/builds now pass; the earlier 120-second WASM timeout is superseded, not a current blocker. Parent is repeating final checks/smoke after the last direct-Promise-await change; that repeat is not claimed complete here. Strict app clippy remains red, so full green Definition of Done is not claimed.

## Latest reported application results

| Check                                                                       | Result and scope                                                                                                                                                                                                                      |
| --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Native app Cargo build and check, including all-targets                     | PASS. Native all-targets does not mean every platform target.                                                                                                                                                                         |
| App tests after Crossfire startup integration                               | **86 PASS**.                                                                                                                                                                                                                          |
| service_framework tests with `lib_transport/rustls_ring,lib_transport/quic` | **63 PASS**.                                                                                                                                                                                                                          |
| Full app `wasm32-unknown-unknown` Cargo check                               | **PASS**, superseding the earlier dependency-build timeout.                                                                                                                                                                           |
| Full app `wasm32-unknown-unknown` Cargo build                               | **PASS**. Not merely an isolated harness check.                                                                                                                                                                                       |
| Trunk packaging                                                             | **PASS**: `trunk build --locked --skip-version-check --dist target/smoke/web-dist`. The offline attempt lacked the cached wasm-bindgen tool; the subsequent download-enabled retry succeeded.                                         |
| Native application smoke                                                    | **PASS**: actual current root-target executable launched, both SQLite databases created/migrated and `PRAGMA integrity_check` returned `ok`; native renderer/window initialized, WM_CLOSE produced exit **0**, no forced termination. |
| Actual Chrome application smoke                                             | **PASS**: packaged WebRunner app, `crossOriginIsolated=true`, nonzero `764 x 485` canvas, both client/server IndexedDB databases, empty startup error, no captured uncaught errors/unhandled rejections.                              |
| Native app deslop with unchanged allowlist                                  | **0 diagnostics**. Not a workspace-wide green claim.                                                                                                                                                                                  |
| WASM app deslop                                                             | **1 measured shallow-components target**. Comparable before-WASM-cfg baseline is unknown; do **not** label this a new violation without a cfg-matched baseline comparison.                                                            |
| Strict app clippy (`-D warnings`)                                           | **FAIL**, existing unrelated dependency diagnostics; not suppressed, repaired, or claimed green. Prior blockers include vibraudio-core, lib_thread, vibravidio-thread and lib_sqlx_macro.                                             |

Native launch/DB/shutdown and Trunk/Chrome details are preserved in [smoke-followup.txt](evidence/smoke-followup.txt). Parent-reported build/test counts above are not fabricated raw logs. The recorded smoke predates the final await-change rerun currently being coordinated by parent; append its outcome after completion rather than assuming success.

## Runtime implementation associated with these results

- Tiny native/web platform startup helpers live in `src/startup`; `main` delegates startup rather than containing both flows.
- WASM Promise APIs are direct extern functions returning `Result<js_sys::Promise, JsValue>`; callers await the returned Promise directly. No direct `wasm-bindgen-futures` dependency and no manual `JsFuture` wrapper.
- Workspace channel/oneshot uses are migrated to Crossfire, including service_framework. Tower `ServiceExt::oneshot` is a service combinator, **not a channel**, and remains unchanged.
- `RemoteHistory` errors use `SharedStr` for shared fanout. Static log messages stay borrowed without allocation. No measured performance improvement follows merely from these implementation facts.

## Supporting earlier tests

Real Edge IndexedDB tests passed query, commit, rollback, persistence/reopen, resets, scope, concurrent insertion stability, page/byte limits and corrupt oversized reads. Node query tests passed; IndexedDB under Node explicitly skipped. Earlier isolated WASM harness check/strict clippy passed, but full app results above now provide stronger compilation evidence.

Startup tests remain registered in `src/config.rs` and preserved in `src/config_tests.rs`. Earlier app-suite runs passed eight tests with and without `alloc-profiling`, covering recovery/reset and feature-gated `--demo-screens`. The promoted app tests, not the removed standalone harness, are the primary startup evidence. Targeted rustfmt/diff checks passed in the implementation session.

## Retained original evidence

All paths below are in this single progress tree:

- [smoke-followup.txt](evidence/smoke-followup.txt): completed native launch/integrity/WM_CLOSE and Trunk/actual Chrome startup evidence. Environmental GPU messages and favicon 404 did not prevent successful startup. This is not exhaustive paging/device/error-path coverage.
- [performance-before-opt.txt](evidence/performance-before-opt.txt): unchanged original user-provided performance report, not a new after-refactor benchmark.
- [deslop-initial-workspace.txt](evidence/deslop-initial-workspace.txt), [deslop-initial-app.json](evidence/deslop-initial-app.json): original structural baseline; historical app cycle count 1.
- [deslop-reaudit-workspace.txt](evidence/deslop-reaudit-workspace.txt), [deslop-reaudit-app.json](evidence/deslop-reaudit-app.json): pre-implementation re-audit; 31 workspace diagnostics, historical app cycle count 1. Raw PowerShell encoding/glyph damage remains; use JSON for exact historical app keys. These are not a matched WASM baseline.
- [early-app-alloc-tests.txt](evidence/early-app-alloc-tests.txt), [early-bus-tests.txt](evidence/early-bus-tests.txt): earlier allocation-report and bus-policy regressions, not current full-run or speedup proof.
- [sqlx-slice-prepare.log](evidence/sqlx-slice-prepare.log), [sqlx-slice-storage-tests.log](evidence/sqlx-slice-storage-tests.log), [sqlx-slice-clippy.log](evidence/sqlx-slice-clippy.log): intermediate SQL correction evidence, predating final runtime integration.

## Remaining limits and validation discipline

Parent will record the post-final-await repeat separately. Startup smoke is now verified, but comprehensive UI paging/reload/reset/errors, device/Linux behavior, account/revision merge and crash-kill recovery are not inferred from it. Reset remains non-atomic and uncoordinated across other processes/tabs. Send/edit/reactions remain L1-only, not durable mutations/outbox. No matched before/after performance improvement is claimed.

Keep one canonical progress tree and the frozen allowlist unchanged. No source/Cargo changes, deletes, or commit were made in this documentation update. A suggestion to maybe commit is not explicit authorization; parent will not commit without an explicit request.

## Final follow-up verification

After direct Promise awaiting and SharedStr error fanout: app tests 86 PASS; full WASM target check PASS; native app deslop count=0. Final Trunk packaging and Chrome readiness PASS; see evidence/smoke-followup.txt for bundle hash and exact scope. No commit created. Strict clippy and target-specific structural caveats above remain.
