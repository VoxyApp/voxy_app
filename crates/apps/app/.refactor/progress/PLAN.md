# Decisions and resume plan

Updated 2026-12-04. Canonical requirements: [current snapshot](../current/README.md), [storage contract](../current/MESSAGE_STORAGE_PLAN.md), [ordered work](../current/REFACTOR_PLAN.md).

## Recorded user decisions

- Deliver a working vertical history slice, not only interface stubs. Preserve the existing single L1 owner, at least ten independent panes and shared `Arc` payloads; implement bounded L1/window/geometry lifecycle rather than permanent full history in RAM.
- Fake L3 owns its own complete persistent history, generates only missing requested ranges, simulates 50–100 ms latency (implemented 75 ms and 60-message windows), and lives behind a separate app server-contract directory. Client L2 owns only its cache. No external server now.
- Recovery is normal/default. Reset client leaves server history untouched; reset server resets **both** server and client. Test persistence/reopen and failures; do not silently regenerate local history in attached UI.
- Native uses existing SQLx SQLite worker and app-owned checked queries; migration/transaction/PRAGMA infrastructure is allowed. Do not rewrite generic filters or service_auth for this slice.
- Browser persistence is IndexedDB, not AudioWorklet memory or an undisclosed memory-only fallback. Surface blocked/quota/transaction failures.
- Future server contract must support stable tenant + partition, buckets/sharding/Scylla, explicit order/revision/tombstone and an opaque cursor; it remains separate from L1/UI and is not implemented distributed storage today.
- SFU/media session closes when media ends. A future gateway connection lives for the app runtime and accepts logout/disconnect; do not invent a fake gateway. Activity/slot availability is server-published and subscriptions use identity/slot.
- Reuse existing bounded Crossfire and lib_bus policies, preserve snapshots and behavior, do not add another message manager or generic event bus. Keep the existing deslop allowlist frozen.
- Explicit documentation override: consolidate the former frozen analysis into one `current/`, preserve useful original evidence, then delete `this/`, `new/`, root/app `progress/` duplicates. No source/Cargo changes or commit for consolidation.

## Resume here

1. Full native build/check/all-targets, app tests (86), service_framework tests (63 with `lib_transport/rustls_ring,lib_transport/quic`), full WASM check/build, Trunk packaging, and native/actual Chrome startup smoke now PASS; see [VALIDATION](VALIDATION.md) and [smoke evidence](evidence/smoke-followup.txt). Parent is repeating checks/smoke after the final direct-Promise-await change; record that repeat separately. Strict app clippy remains FAIL on unrelated dependencies. Native app deslop is 0; measured WASM app shallow-components target is 1 with unknown comparable baseline, not a proven new violation.
2. Implement portable server errors, epochs/revision merge and before/after/around/opaque-cursor contract without inventing Scylla or a real service.
3. Implement bounded resident/queued bytes, range pins/eviction and pane-open/close registration independent of visibility. Measure geometry/search/staged-file/attachment costs.
4. Add mutations/server ack then durable outbox. Sending/edit/reactions currently remain L1-only.
5. Keep real gateway/service/activities/Scylla and media capability/publish-gating work separately approved.

Current implementation and limitations: [SESSION-RESULT](SESSION-RESULT.md). Consolidated history: [CHANGES](CHANGES.md). Tests/builds remain parent-owned; this documentation pass runs only documentation integrity checks. Startup helpers in `src/startup` are implemented, workspace channel/oneshot uses now use Crossfire (not the unrelated Tower ServiceExt::oneshot), and Promise APIs directly return/await `js_sys::Promise` without a direct wasm-bindgen-futures dependency or manual JsFuture wrapper. No commit was created; a possible future commit requires explicit authorization.
