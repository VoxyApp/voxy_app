# Refactor plan — canonical post-implementation snapshot

## Status

This is a continuation plan, not a claim that the entire roadmap is complete. Final native/WASM/build/package/smoke validation is recorded in [`../progress/VALIDATION.md`](../progress/VALIDATION.md) and [`../progress/evidence/smoke-followup.txt`](../progress/evidence/smoke-followup.txt). Strict app clippy remains blocked by unrelated dependency diagnostics. Preserve existing behavior and do not add a second message owner.

## Completed boundaries

1. **Startup/lifecycle:** native recovery by default; client-only and combined server+client reset; separate persistent stores; visible failure paths. Browser namespace/reset/recovery flags exist through IndexedDB.
2. **L1 ownership:** `MessageViewStore` is the single current-record/view owner. Ten panes have independent view state and shared `Arc` records/payloads. Geometry remains pane-local.
3. **L2/L3 vertical slice:** client SQLite cache and fake server use separate owners and DB files. L2 is checked and bounded; L3 owns full persistent fake history, has 75 ms latency, generates only missing messages in a 60-message request, commits before reply, and exposes only the contract to the client runtime.
4. **Coordinator:** L1 hit, contiguous L2 coverage check, L3 fallback, cache-before-L1 publication, cursor deduplication, bounded completion apply, retryable errors, and shutdown drain are implemented.
5. **Browser adapter:** IndexedDB client/server storage, local promise transactions, bounded Crossfire request lifecycle, scope/namespace keys, reset and transaction-complete semantics are implemented and validated through full WASM check/build, Trunk packaging, and actual Chrome WebRunner smoke. Direct Promise extern APIs are used; no `wasm-bindgen-futures` direct dependency or manual `JsFuture` wrapper is used.
6. **Structural/media slices:** registry-owned dock embedding and shared media disconnect/SFU lifetime are implemented; no fake gateway was added.

## Remaining order

### P0 — recorded passing validation and final repeat

- Full native cargo build/check/all-targets, app tests, full WASM check/build, Trunk packaging, native SQLite integrity/WM_CLOSE smoke, and actual Chrome WebRunner/IndexedDB smoke pass. See [`../progress/VALIDATION.md`](../progress/VALIDATION.md).
- Native app deslop is zero with the unchanged allowlist. WASM app deslop reports one measured shallow-components target, but the comparable WASM baseline is unknown; do not classify it as a new violation without a before/after cfg comparison.
- Parent is repeating checks/smoke after the final direct-Promise-await change; that repeat is not yet claimed complete. Strict app clippy remains a known failure in unrelated dependencies. No commit was created; parent must not commit without explicit approval.

### P1 — contract hardening

- Define portable typed errors and session/account epochs across async boundaries.
- Replace demo-only assumptions with a server contract for tenant + partition identity, stable ordering/revision/tombstone, and opaque cursors. Keep the future Scylla bucket/partition implementation in a separate server boundary. Add before/after/around only when the server ordering contract exists.
- Add late/reversed/duplicate result, edit/delete, account switch, and same-revision conflict tests. Current fake sequence ceiling (`1_000_000`) is a test limitation, not discovery.

### P2 — bounded memory and pane lifecycle

- Add a global queued/resident byte budget, bounded L1 resident set, eviction and explicit range pinning. Measure unique payload bytes, pages, geometry, old revisions, queued/inflight work; `Arc::strong_count` is not an eviction policy.
- Register pane open/close independently from draw visibility; preserve hidden-pane anchor and avoid reloading on every reappearance. Shared `Arc` records exist, but shared page-cache centralization is not complete.
- Optimize search normalization/clones, staged-file clones, geometry range sums, and attachment COW only after matched workload measurements.

### P3 — mutations and product services

- Add server mutation/ack semantics, then a durable client outbox with operation IDs, retry, deduplication, and crash recovery. Current send/edit/reactions are L1-only and must not be described as delivered.
- Later add real service/gateway runtime lifetime, activity/slot subscriptions, SFU hot-slot behavior, and distributed Scylla storage. Do not implement these as a local fake in the app slice.

## Explicitly not doing

No mechanical rename/re-export, second `MessageStore`, broad generic repository/event-bus framework, all-history L1 load, UUID chronology, AudioWorklet persistence, SQLx-to-IndexedDB equivalence claim, or source/Cargo changes in this documentation-only consolidation.

## Per-slice verification

Use the existing project commands and current parent constraints: native app tests, targeted storage/runtime tests, app deslop with the frozen allowlist, clippy output with dependency failures identified, formatting/diff checks, full WASM check/build, Trunk packaging, native smoke, and browser WebRunner/IndexedDB smoke. Never add a deslop allowlist entry to silence new debt. `Tower ServiceExt::oneshot` is not a channel and remains unchanged.

Evidence and current results are indexed in [`../progress/VALIDATION.md`](../progress/VALIDATION.md); the latest resume point is [`../progress/SESSION-RESULT.md`](../progress/SESSION-RESULT.md).
