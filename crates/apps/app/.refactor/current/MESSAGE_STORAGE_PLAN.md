# Message storage contract

Updated 2026-12-04. Requirements below remain binding even where the current vertical slice is incomplete. Status and evidence: [README](README.md), [validation](../progress/VALIDATION.md).

## Ownership and read flow

```mermaid
flowchart TD
    Panes[At least 10 independent panes] --> L1[One MessageViewStore with shared Arc records]
    L1 --> Runtime[Demand coordination and bounded apply]
    Runtime --> L2[Client cache only]
    Runtime --> Contract[Separate message_server contract]
    Contract --> Fake[Fake L3 full persistent history]
    Fake --> ServerDB[Separate server database]
    L2 --> Results[Owned bounded results]
    Contract --> Results
    Results --> L1
```

- A pane owns its scroll/anchor/offset, draft, selection, width and layout state. Three internal windows of 20 messages are a prefetch policy, not a three-pane limit. Support at least ten panes of the same conversation with equal or disjoint ranges/widths.
- `MessageViewStore` remains the single current-record owner; panes borrow/read immutable snapshots and share `Arc` records/payloads. Do not copy strings/attachments/PCM per pane or add a competing channel store. Shared pages are a goal, not already a centralized cache.
- L1 hit performs no DB/network/serde or per-draw task creation. Coordinator checks client L2 first, distinguishes complete/partial/miss/error from server end, and requests L3 on missing coverage. Current runtime requires contiguous demo coverage and commits remote history to L2 before L1 publication; optional degraded write-behind is not an implemented delivery guarantee.
- Identical conversation/cursor requests are deduplicated today. Full overlapping-range coalescing, gap-only fetch, after/around, source/session epochs and revision-aware remote merge remain requirements.
- Apply is bounded to four completion events per UI frame with completion wakeups and rescheduling of an exhausted budget; draw never waits on workers. Hidden panes are not closed panes: open/close registration must outlive visibility and preserve anchors.

## L1 memory and geometry — required, not finished

L1 is a bounded runtime projection, never the complete durable history. Define explicit resident/queued byte budgets and range pins; account for unique payloads, pages, pane geometry, old snapshots/revisions, serialized writes and inflight results. Bounded queue slots alone do not bound retained memory (64 × 4 MiB can permit about 256 MiB in one queue). Ten disjoint panes must reduce prefetch or prioritize visible ranges under pressure, not pin unlimited history.

Keep geometry pane-local and keyed/invalidate by content revision, width, font/style/DPI and relevant layout state. Lazy-evict geometry separately. Preserve anchors when unknown-height estimates change, pages prepend or records disappear. Avoid all-history scans for a warmed viewport; consider measured revision/block aggregates before a complex index. Preserve immutable old snapshots; isolate shared heavy attachment payloads before optimizing costly COW. `Arc::strong_count` is not residency policy and ten visible panes still pay render/layout CPU.

## L2 client cache

- Native: existing SQLx/SQLite worker, migrations, WAL, transactions, scope fixed by trusted construction, checked `query!`/`query_as!` app message operations and exact offline metadata. UI gets no executor/raw server repository. Infrastructure migration/transaction/PRAGMA APIs and test corruption SQL remain allowed; this requirement does not authorize rewriting `service_auth` or generic filters.
- SQLx macros check schema/types at compile time, not runtime disk failures or allocation freedom. Strict fixed-width IDs and tombstone 0/1 validation remain necessary. Consuming `Bytes -> Vec` can reuse storage in some cases, not guarantee zero copies.
- Storage carries stable tenant/account/conversation/server identity, sequence/order, message ID, revision/tombstone, versioned payload and explicit coverage. Do not persist a server's UI index. Native cache revision guards exist; deterministic equal-revision/permanent-tombstone cache policy is not the future server conflict protocol.
- Ready/error, Full/Closed ownership, FIFO flush and acknowledged shutdown must remain tested. Drain completions while joining to avoid result-queue deadlock. Cache persistence is not an outbox or proof of delivery.
- Current durable cache has per-record/page/batch limits, but global cache retention/eviction and account/ACL purge policy are unfinished. Local encryption/key retention is a separate security decision.

## L3 fake now; server contract later

The contract lives in separate `src/message_server/`, independent of UI rendering. Fake L3 owns its **own full persistent database**, separate from client L2; it never exposes that repository to the client. A request waits **75 ms** (within the approved 50–100 ms simulated latency), returns a window of **60** and generates/commits **only missing** records. Existing committed IDs/content survive client reset and reopen. UUIDs are opaque identities; explicit sequence orders the demo, whose latest ceiling is `1_000_000`.

No external server is required now. Future Scylla storage is a server-side design: tenant + partition identity, bounded time/size buckets and shard routing, stable conversation/message IDs, revision/tombstone/conflict semantics, request/session epoch, complete coverage/end markers, and a **server-owned opaque cursor** that can cross buckets without leaking physical layout to UI. Current app `Cursor` exposes demo sequence/ID and before-only live messages: it is **not** that opaque production protocol. Define before/after/around, latest discovery, authorization, retries and invalidation before replacing the fake; keep the server implementation/contract boundary separate, without putting Scylla dependencies or bucket iteration in L1.

## Browser

Use persistent **IndexedDB**, with separate origin-local client/server databases and namespace/scope keys; not SQLx native SQLite, shared audio memory, localStorage or AudioWorklet. Rust logical scope/order/validation semantics should match native, not necessarily native `Send` traits/executors. Local futures run with `spawn_local`, bounded Crossfire non-waiting endpoints, no unsafe `Send`. WASM Promise APIs now call direct extern functions returning `Result<js_sys::Promise, JsValue>` and await the returned Promise; there is no direct `wasm-bindgen-futures` dependency and no manual `JsFuture` wrapper.

A successful request is not a committed transaction: acknowledge `oncomplete`, surface abort/quota/blocked/corrupt errors and do not silently fall back to memory. Current page limit is 60 rows, 256 KiB/row and 4 MiB/page. Browser persistence is subject to origin eviction, suspension and permissions; commit is not OS fsync. Current version-1 live-message schema rejects tombstones/unsupported versions and revisions beyond JS safe integer range; future full revision semantics require an encoding/schema update. No unload flush, cross-tab reset protocol, automatic repair or general upgrade migration is promised. Full WASM check/build, Trunk packaging, and actual Chrome WebRunner smoke passed; see [`../progress/evidence/smoke-followup.txt`](../progress/evidence/smoke-followup.txt).

## Startup, reset and recovery

Native examples (default data directory is `./runtime/voxy`, relative to process working directory):

```text
cargo run -p app -- --data-dir ./runtime/voxy
cargo run -p app -- --data-dir ./runtime/voxy --reset-client
cargo run -p app -- --data-dir ./runtime/voxy --reset-server
```

Normal/default is recovery. Client reset deletes only `client.sqlite`/WAL/SHM; server reset deletes **both** client and server sets, with server reset winning either flag order. Prepare before opening handles; preserve unrelated/nested files and recovery sidecars. Require no concurrent process using either DB; preflight does not supply cross-process locking or atomic two-DB deletion. Stop startup on error. Recovery/reopen and rollback are tested; actual process crash-kill recovery is not.

Browser `?data-dir=NAME` selects a namespace, not a filesystem path. `?reset-client&data-dir=NAME` clears client only; `?reset-server&data-dir=NAME` clears both. Remove reset flags before later reload and close other DB-owning tabs. Blocked deletion is an error. Fixed `[1;16]` demo tenant/account values on both platforms are not authentication or tenant authorization.

## Updates, outbox, search and backpressure

Current history loading is before-only/live-only. Send/edit/reactions are **L1-only**, not durable user changes. Future remote merge must reject stale scope/epoch/revision results and retain tombstones until an agreed sync watermark. Durable sending requires persisted operation intent, idempotency IDs, retry after crash, server ack mapping and bounded durable Full handling; UI must distinguish pending/local durability/delivery. Large attachment/media files need separate immutable handles, not PCM JSON on each reaction.

Use existing bounded Crossfire queues for new command/results, including the workspace channel/oneshot migration and service_framework coverage; explicit retry/resync/error on Full/Closed, no blocking UI send/receive, and message **and byte** limits. `Tower ServiceExt::oneshot` is a service combinator, not a channel, and remains unchanged. Reuse existing `lib_bus` policies (`Block`, `DropNewest`, `Disconnect`) where fanout is needed; do not add another bus or ten same-thread pane channels. Latest-value video remains latest-value, not an unconditional FIFO migration.

Global/offline history search must not load all L2/L3 into L1: async scoped ID/snippet results should open via around demand. Cache normalized queries by context/data revision only after measurement; preserve Unicode/current search semantics.

## Immediate priority: durable sending with nonce

Approved next implementation, ahead of further refactoring:

- Create a random stable client nonce for each logical send; optimistic message appears immediately in all local views, with explicit saving/pending/failed state.
- Persist intent in client `pending_messages` before contacting server. Restart recovers pending intents; network timeout/lost acknowledgement never creates a new nonce.
- Server atomically stores nonce deduplication and the accepted message; repeated identical nonce returns the original message ID/sequence/revision. Conflicting content for an already-used nonce is an explicit error. Deduplication is scoped by tenant/account/conversation.
- Ack echoes nonce and canonical message. Client atomically promotes canonical message into cache and removes the pending row, then reconciles the optimistic L1 record without duplicates.
- Missing acknowledgement uses bounded retries or a visible error with an explicit retry button; the same nonce is retained. Acknowledged server acceptance is not recipient read/delivery.
- Cover server commit followed by lost ack, restart with pending intents, queue Full/Closed, commit failures, retry/dedup and native/browser parity. Never claim success on enqueue alone.

## Acceptance coverage

Ten equal/disjoint panes, shared `Arc` identity and old snapshots; range fetch/decode dedup; L1/L2 hits, partial/error/offline and remote end; reversed/duplicate/stale edit/delete results; account/reconnect epochs; Full/Closed/shutdown backpressure; byte budgets and eviction while pinned; hidden-tab restore; width/DPI/theme/attachment invalidation; startup/corrupt/schema/rollback/quota failures; recovery and both reset modes; real browser commit/reload and full app smoke. Outbox crash/retry/ack tests belong to its future slice. Existing passing tests cover subsets, not the whole checklist.
