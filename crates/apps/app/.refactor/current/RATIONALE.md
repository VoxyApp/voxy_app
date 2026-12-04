# Decisions and evidence

Updated 2026-12-04 from the newer architectural audit, recorded user approvals, implementation results, startup follow-up and final parent validation/smoke cycle. This supersedes both previous analysis trees.

## Why these boundaries

- **One existing message owner:** `MessageViewStore` already provides immutable `Arc` records and independent views. Completing demand/merge/lifecycle under that owner avoids a fourth store or a parallel prototype viewport architecture.
- **Separate client and server:** fake L3 must own full persistent history and generate missing data with realistic latency; client L2 is only a cache. Client reset must demonstrate server recovery rather than regenerate local mocks. Runtime only knows a server contract.
- **Platform-specific persistence:** native SQLx SQLite worker and browser IndexedDB share logical identity/order/error semantics, not an executor or `Send` requirement. Shared WASM/audio memory is not a database. AudioWorklet remains a realtime audio boundary.
- **App-owned checked SQL:** generic repository support remains reusable; specialized history/revision queries belong in app. SQLx checking is a compile-time correctness aid, not a performance/tenant-authorization guarantee. Existing infrastructure SQL stays allowed.
- **Composition owns embedding:** registry lends the screen a narrow dock adapter/callback; screen code does not receive the whole concrete application environment. This is a responsibility change, not a re-export to hide a lint.
- **Media session differs from gateway:** media/SFU lifetime ends with media session teardown; a future gateway remains a runtime-wide service connection accepting logout/disconnect commands. Neither pane visibility nor absence of a fake gateway should redefine this contract.

## Before / implemented direction

```mermaid
flowchart TD
    Before[Before] --> Cycle[App and screens knew each other]
    Before --> Detached[L1 mock and detached client storage]
    Cycle --> Adapter[Registry owns dock embedding]
    Detached --> Shared[One shared L1 and independent panes]
    Shared --> Runtime[Bounded client coordinator]
    Runtime --> Client[Client cache]
    Runtime --> Boundary[Separate server contract]
    Boundary --> Fake[Persistent fake server]
```

This does not mean all narrow projections, bounded residency or future remote merge are finished. The decisive limits are in [MESSAGE_STORAGE_PLAN](MESSAGE_STORAGE_PLAN.md) and [resume result](../progress/SESSION-RESULT.md).

## Evidence and interpretation

- Original user-provided performance report is preserved unchanged in [canonical progress evidence](../progress/evidence/performance-before-opt.txt). It was confirmed current **at the original audit**, not rerun by this consolidation and not a post-implementation benchmark. Historical release open chat: 1.4 ms / 2,205 allocations / 826,522 bytes per frame; vertical split: 5.6 ms / 10,239 / 2,957,425. Debug is a separate series; capped 75 FPS does not measure uncapped throughput.
- [Initial app deslop](../progress/evidence/deslop-initial-app.json) and [re-audit app deslop](../progress/evidence/deslop-reaudit-app.json) record the old app/screens cycle; raw [initial](../progress/evidence/deslop-initial-workspace.txt) and [re-audit](../progress/evidence/deslop-reaudit-workspace.txt) workspace output preserve baseline debt. PowerShell captures contain damaged glyphs/UTF-16; JSON is authoritative for exact app keys. Current reported native app result is zero with the unchanged allowlist; workspace is not green. The measured WASM app result is one shallow-components target, with an unknown comparable WASM baseline; it cannot be called a new violation without a cfg-matched before comparison.
- Latest validation is indexed only in [VALIDATION](../progress/VALIDATION.md). Historical 50/54/65/66-test intermediate results do not override the recorded native 86-test result. Full WASM check/build, Trunk packaging, and actual Chrome WebRunner smoke now pass; [smoke evidence](../progress/evidence/smoke-followup.txt) records `crossOriginIsolated=true`, nonzero canvas, both IndexedDB databases, and no startup errors. This is startup/integrity evidence, not durable mutation or measured performance proof.
- The newer audit's historical 82 files / 20,140 LOC and four exact clones (69 lines, 0.34% over a different 78-file scan) were structural hints, not current measurements or justification for a generic framework. Generated trees/signatures/dependency reports were discarded as stale, reproducible snapshots rather than preserved as another plan.

## Allocation discipline retained from the original requirements

Borrow `&str`/records/iterators on draw. Reuse existing `voxy_common` allocator, `SharedStr` and `StackStr`; do not create a new shared/allocator abstraction or convert all strings to `Arc`. Outer message `Arc` already shares owned strings. Internal sharing is useful across revisions/owners, not inherently everywhere. `SharedStr` formatting/from-owned conversion may allocate; `into_cow` may copy. `StackStr` truncation must never silently replace arbitrary user text. Preserve `Bytes`-backed video/latest-frame semantics; texture upload ownership and backend allocation still need real measurement.

Measure matched commit/toolchain/features/profile, dataset, pane count/width, resolution and warm-up; report median/p95/p99 frame time, allocs and bytes, plus retained heap separately. UI TLS counters miss workers, global counters include unrelated work, and bytes counters are allocation traffic rather than live RAM. Zero allocation is a target for named warmed L1/queue operations, not a promise for the entire egui frame, cold layout, DB/codec or device startup. No before/after speedup has been established.

## Final runtime follow-up

Platform startup lives behind small native/web helpers in `src/startup`, keeping `main` small. WASM Promise extern APIs return `Result<js_sys::Promise, JsValue>` and await the returned Promise directly; no direct `wasm-bindgen-futures` dependency or manual `JsFuture` wrapper remains. Workspace channel/oneshot uses migrated to Crossfire, including service_framework; Tower's `ServiceExt::oneshot` service operation is deliberately unchanged. `RemoteHistory` errors use `SharedStr` for shared fanout; static logging stays borrowed without allocation. These are implementation facts, not measured speedup claims.

## Deferred product requirements, not deleted requirements

Room is collaboration context, Activity is a session, and Dock pane is only its local view. Membership/document life must not depend on an open pane. Future server-published activity/availability/slot events are subscribed by identity/slot. A user drop means an invitation, never forced join or automatic mic/camera enablement; Pending/Accepted/Declined/Expired/Cancelled invitation and Joining/Joined/Leaving/Failed membership are separate. Require authorization, consent, idempotency, expiry, retry and reconnect before activation.

Reliable durable commands, ephemeral presence/cursors, low-latency media and resumable/integrity-checked file transfer have different bounded transport policies. Reuse existing protocol IDs and mature collaboration engines; choose CRDT versus server-ordered/OT only after explicit protocol/product approval. Files, diagrams and text need not share one sync algorithm. These remain deferred, alongside real gateway/service/Scylla buckets, SFU hot slots, publish-gating mute and device/browser teardown verification. No production service or major subsystem is authorized by this documentation cleanup.

## Consolidation policy

The user explicitly revoked the old frozen-document rule for this task. Requirements and implementation limitations were merged before removing the old analysis directories; minimal original measurement/structural evidence was relocated into the single progress tree. Historical step instructions and one-shot patch scripts were removed after merging their useful results. Source tests and source/Cargo files remain untouched. No commit was made.
