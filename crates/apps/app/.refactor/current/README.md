# Canonical refactor snapshot

Updated 2026-12-04 after the final parent validation/smoke cycle. This directory is the sole current plan; `../progress/` is the resume history and evidence index. The former `.refactor/this` and `.refactor/new` analysis trees were consolidated and removed.

## Current implementation

- **L1:** one `MessageViewStore` owns current records, views, history, revisions, and geometry invalidation. Ten independent panes share `Arc` payload/records while keeping pane-local scroll, draft, selection, width, and geometry. Ten panes do not mean ten data windows or ten payload copies.
- **L2:** native client cache is a separate SQLx/SQLite worker with bounded Crossfire queues, scope, transactions, checked app queries, revisions/tombstones, keyset-before paging, lifecycle acknowledgements, and client-only reset. The runtime reads L2 first and writes remote results to client cache before L1 publication.
- **L3:** `message_server/` is the separate app-owned server contract. The native fake owns a separate full persistent history database, waits 75 ms per request, generates exactly missing records for a requested window of 60, commits before responding, and uses opaque UUIDs plus an independent sequence. This is not a real service, Scylla, QUIC, gateway, or future-ordering discovery implementation.
- **Shared errors/logging:** `RemoteHistory` errors use `SharedStr` for shared fanout; static logging remains borrowed without allocation.
- **Runtime:** identical conversation/cursor work is deduplicated; broader overlapping-range coalescing remains open; result/application queues are bounded; at most four completions are applied per UI frame; stale/error results remain visible and retryable. Server storage is not exposed to the client runtime.
- **Browser:** client and fake-server persistence use IndexedDB with local async transactions and no AudioWorklet database or unsafe `Send`. Browser keys are namespace/scope based; transaction `oncomplete` is the commit acknowledgement. Full application WASM check/build, Trunk packaging, and actual Chrome WebRunner smoke now pass; details are in [smoke-followup.txt](../progress/evidence/smoke-followup.txt).
- **Runtime boundaries:** WASM Promise APIs use direct extern functions returning `Result<js_sys::Promise, JsValue>` and await the returned Promise; there is no direct `wasm-bindgen-futures` dependency or manual `JsFuture` wrapper. Platform startup is split into small native/web helpers in `src/startup`. Crossfire covers workspace channel/oneshot migrations, while `Tower ServiceExt::oneshot` remains the unrelated Tower service combinator.
- **Startup/recovery:** normal mode recovers existing client/server state. `--reset-client` removes only client DB sidecars; `--reset-server` removes both sets and regenerates fake history. Reset is preflighted but not cross-process locked or crash-atomic. Browser query flags mirror the policy.
- **Media:** logout/leave share one disconnect path; the SFU session closes after the final rig and command queue are drained. No independent gateway was invented; gateway lifetime is a future runtime concept. A blocked serial startup can still delay queued stop.
- **UI boundary:** dock embedding/geometry belongs to the registry adapter; screen columns no longer import concrete app/dock state. The recorded native app deslop result is zero with the unchanged allowlist; the WASM app run reports one measured shallow-components target, but the comparable WASM baseline is unknown, so it is not classified as a new violation.

## Non-goals and implementation limits

No production Scylla buckets/sharding, tenant+partition server deployment, real remote server, durable outbox/mutation acknowledgement, CRDT/OT, activity service, or new gateway exists. The future server contract must use stable tenant + partition identity, server ordering/revision/tombstone, and an opaque cursor; do not infer chronology from UUIDs or `IndexMap` position. Keep that future contract in a separate server directory/boundary.

L1 still needs a global byte/resident budget, eviction and explicit pinning; hidden-pane registration/anchor lifetime is not fully solved. UI send/edit/reactions remain L1-only. Geometry/search/staged-file/attachment allocation cleanup is not a measured completion. Reset across two databases is not atomic.

Parent-owned runtime wiring has passed the recorded native/full WASM/package/smoke checks. Parent is repeating checks/smoke after the last direct-Promise-await change; that repeat is not claimed complete here. Strict app clippy still fails on unrelated existing dependencies, and the WASM deslop baseline remains unknown. No performance improvement or durable mutation/outbox completion is claimed.

## Canonical links

- [codec_concept.md](codec_concept.md) — proposed schema-driven MessagePack proc-macro, generated partial/header views, Bytes ownership, converters, model/token adoption and validation gates. Concept only, not implemented.

- [REFACTOR_PLAN.md](REFACTOR_PLAN.md) — ordered remaining work and boundaries.
- [MESSAGE_STORAGE_PLAN.md](MESSAGE_STORAGE_PLAN.md) — L1/L2/L3 contract, cache limits, future server contract, and tests.
- [RATIONALE.md](RATIONALE.md) — concise decisions, evidence, and limitations.
- [../progress/SESSION-RESULT.md](../progress/SESSION-RESULT.md) — latest implementation result.
- [../progress/VALIDATION.md](../progress/VALIDATION.md) — validation matrix and baseline caveats.
