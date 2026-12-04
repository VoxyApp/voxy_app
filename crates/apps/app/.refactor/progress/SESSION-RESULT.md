# Session result and resume point

Updated 2026-12-04. Canonical requirements: [current/README](../current/README.md). History: [CHANGES](CHANGES.md). Validation authority: [VALIDATION](VALIDATION.md). Parent reports full native/WASM/package/smoke checks passing and is repeating checks/smoke after the last direct-Promise-await change; that repeat is not claimed complete here.

## Delivered history slice

- StartupConfig recovery by default, explicit data directory and reset policies; separate native client/server databases and acknowledged shutdown. Client reset preserves committed server IDs/content; server reset clears both.
- Separate message_server contract/domain and fake L3 with own full persistent DB, missing-only 60-message generation, 75 ms latency and explicit demo sequence independent from opaque UUID identity.
- Client runtime is L2-first, checks contiguous coverage, refills from L3, commits client cache before L1 publication, deduplicates identical cursors and applies at most four completions per UI frame. Attached L1 does not generate local history; shared Arc records serve ten independent panes.
- Actual app message SQL is checked by SQLx macros with regenerated offline metadata and write-side tombstone validation. Infrastructure SQL remains distinct.
- Browser IndexedDB client/server adapters provide persistent namespace/scope keys, transaction-complete acknowledgement, reset/recovery, visible errors, bounded Crossfire local endpoints and spawn_local without unsafe Send or AudioWorklet DB. Startup is wired; full WASM check/build, Trunk packaging and actual Chrome WebRunner startup smoke now PASS. Promise extern functions return `Result<js_sys::Promise, JsValue>` and await the returned Promise directly, without a direct wasm-bindgen-futures dependency or manual JsFuture wrapper.
- Dock embedding belongs to registry, chat list uses borrowed passes, logout/leave share media disconnect and SFU session closes after the last rig/queued command.
- Startup tests are promoted into real src/config_tests.rs; eight tests pass with and without alloc-profiling. --demo-screens is feature-gated. The old progress harness is removed as superseded, not the source tests.

## Acceptance snapshot

Native app build/check/all-targets **PASS**; app tests after Crossfire startup **86 PASS**; service_framework tests **63 PASS** with `lib_transport/rustls_ring,lib_transport/quic`. Full WASM app Cargo check **and build PASS**, superseding the earlier timeout. Trunk packaging **PASS**. Actual native launch created/migrated both SQLite databases, both integrity checks returned ok, and WM_CLOSE exited **0**. Actual Chrome app smoke **PASS**: crossOriginIsolated true, nonzero WebRunner canvas, two IndexedDB databases and no startup errors. See [smoke-followup.txt](evidence/smoke-followup.txt).

Native app deslop **0** with unchanged allowlist; WASM app deslop reports **1 measured shallow-components target**, but the comparable WASM baseline is unknown, so a new violation is not established. Strict app clippy still **FAILS** on unrelated existing dependencies. No measured before/after speedup or durable mutation completion is claimed. Parent's repeat after the final await change remains separately pending. Details: [VALIDATION](VALIDATION.md).

Small platform startup helpers live in `src/startup`. Workspace channel/oneshot uses migrated to Crossfire, including service_framework; Tower ServiceExt::oneshot is unrelated and unchanged. SharedStr RemoteHistory error payloads support shared fanout; static logging remains borrowed without allocation.

## Resume concerns

1. Record parent's post-final-await repeat without discarding the completed native/full WASM/package/smoke evidence. Strict clippy and a cfg-matched WASM deslop baseline comparison remain distinct follow-ups.
2. Before-only/live-only demo history; sequence ceiling 1_000_000, contiguous coverage, incomplete portable typed-error semantics (RemoteHistory fanout now uses SharedStr), and absent complete remote epoch/revision/tombstone merge are not a production protocol. Future tenant+partition/bucket/Scylla and opaque-cursor contract stays server-side; no external server exists now.
3. UI send/edit/reactions are L1-only, not durable delivery/outbox or guaranteed recovery of user-created messages.
4. Global resident/queued byte budgets, eviction/pins, bounded L1 and hidden-pane open/close lifecycle remain incomplete. Shared records exist; centralized shared pages do not.
5. Search normalization/clones, staged-file clones, linear geometry sums and heavy attachment COW still need measured work.
6. Reset has no cross-process/cross-tab coordination and is not atomic across the two DBs. Close other owners first; recovery/reopen/rollback is covered, actual crash-kill is not.
7. Browser storage may be evicted/suspended; live-message version-1 schema and JS-safe revision bounds are limitations, no automatic repair/general migration or unload flush guarantee.
8. No real gateway/service/Scylla/activity slots/SFU hot-slot protocol. Gateway lifetime is a future app-runtime concept, distinct from SFU media lifetime. Blocked serial media startup can delay stop; actual publish-gating mute/browser track teardown/device behavior remain follow-up.

## Documentation handoff

User explicitly authorized consolidation/removal of frozen this/new. Four current documents now hold requirements/limitations; one progress tree holds decisions, concise history, results and minimal evidence. Root startup note is merged above and into CHANGES/VALIDATION. Obsolete step instructions, source-patching scripts, duplicate logs and standalone startup harness were removed only after consolidation. Source/Cargo/allowlist and live config_tests remain untouched by this task. No further deletes or commit were made; a potential commit requires explicit authorization.
