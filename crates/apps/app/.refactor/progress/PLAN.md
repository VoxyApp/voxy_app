# Decisions and resume plan

Updated 2026-12-04. Canonical requirements: [current snapshot](../current/README.md), [storage contract](../current/MESSAGE_STORAGE_PLAN.md), [ordered work](../current/REFACTOR_PLAN.md).

## Realtime cooperation — binding architectural requirement

Realtime collaborative editing of documents, code, diagrams, charts and drawing is a product requirement, not an optional extension. Current refactoring must preserve a path to typed document operations, stable operation identities, durable local intent/recovery, reconnect/resync, immutable shared projections and platform-independent storage/transport contracts.

Merge/conflict policy belongs to each document domain and versioned model, not to lib_bus, SQLite/IndexedDB or a generic last-write-wins timestamp rule. UUID v7 is identity/time locality, not causal order. Durable edits, ephemeral cursors/presence and media have separate delivery policies. Document/session lifetime is independent of Dock pane lifetime. Bus notifications are not an operation log or a durability acknowledgement.

CRDT/OT/server-ordering engine selection remains a later approved implementation step; no claim is made that collaboration or merge is already implemented. Reuse mature engines where appropriate; do not invent one universal merge algorithm for all file types.

## Protocol/model boundary correction — in progress

- Utf8Bytes now belongs to lib_protocol::types (private immutable Bytes, checked UTF-8 construction, shared slicing, validated binary serde). Removed the temporary lib_utils text module/export; SharedStr consumes the protocol primitive.
- lib_models no longer depends on lib_transport. Shared Kind/StreamKind/WantedStream/OpenedStream live in lib_protocol::types; transport preserves compatibility reexports. Domain stream markers remain models; networking extension helpers live in service_framework's opt-in model-streams integration, with service_voice callsites updated.
- ChatMessage uses protocol Utf8Bytes and typed history events; ChatIngress checks version/service/kind/body and preserves original Envelope<Bytes>. It currently uses owned serde decoding, NOT zero-copy payload field decoding.
- Native checks: lib_protocol 148 passed; lib_models 13 passed; voxy_common 13 passed; app 105 passed. WASM app check passed. Existing strict lint debt remains separately tracked.
- Not complete: app demo storage/runtime still uses ChatMessageItem. Project shared chat models are not yet the sole end-to-end message representation. No live chat gateway integration or generated MessagePack codec is claimed. No new commit for this correction yet.

## Codec concept — design deliverable

The detailed concept is [../current/codec_concept.md](../current/codec_concept.md). It specifies a single schema declaration with generated full/partial/domain codecs, explicit raw MessagePack payload versus bin semantics, checked Bytes-backed views, custom field adapters, runtime/proc-macro dependency direction and phased adoption across protocol/models/app and selected token payloads. Includes audit findings to verify (integer overflow, bin tag families, array arity), cryptographic token boundaries, independent vectors and benchmark gates. No codec implementation or claimed speedup in this documentation step.

## TODO — generated MessagePack model codec

User-requested follow-up: design a proc-macro that generates MessagePack serialization/deserialization from model fields and attributes, following the declarative approach of lib_sqlx. Reuse/audit existing lib_models service macros and protocol codec before introducing another generator; consolidate duplicated MessagePack layout logic across modules.

- Support field attributes describing wire representation, validation and Bytes-backed fields; exact syntax remains a design task.
- Decode from an owned immutable Bytes buffer and construct checked subranges (Bytes::slice / split_to) for selected binary/text fields instead of materializing each field through generic serde. Treat SubBytes as a conceptual view until an existing type is found; do not invent a duplicate byte owner.
- Validate MessagePack tags, lengths, overflow, nesting/allocation budgets and UTF-8 before exposing typed values. Bytes sharing must preserve the backing owner and field boundaries, never rely on unchecked offsets from untrusted input.
- Generate encode/decode from one schema source, with explicit field order, enum discriminants and version/evolution rules; avoid serializing pointers, in-memory layout or UI-only fields.
- Integrate with existing Envelope payload/kind dispatch and lib_protocol::types primitives; keep lib_models independent of networking. Utf8Bytes belongs in lib_protocol::types, not lib_utils.
- Provide compile-fail tests for invalid/conflicting attributes and unsupported layouts, binary golden vectors, differential tests against existing MessagePack codec, malformed/truncated/fuzz tests, native/WASM tests, and allocation/backing-pointer benchmarks.
- Benchmark full payload decoding separately from header parsing. No blanket zero-copy claim: storage/browser crossings and copied/owned fields may still allocate; small slices may retain large receive buffers.

This is a TODO/design item, not an instruction to implement the proc-macro during the current dependency-boundary correction.

## Approved binary and bus direction — 2026-12-04

User permits breaking development schemas: no JSON legacy compatibility required.

1. Replace message/pending/fingerprint JSON with lib_protocol MessagePack codec. SQLite BLOB and IndexedDB Uint8Array hold binary payloads; IndexedDB metadata uses typed Rust conversions, not JSON parse/stringify. Old development stores require explicit reset.
2. Reuse shared server/client models in lib_models; keep presentation-only state out of wire models. Introduce validated immutable Bytes-backed UTF-8 ownership before unchecked string access; no public unchecked Bytes variant. Avoid assuming ordinary serde Bytes decoding preserves receive-buffer ownership.
3. Extend existing lib_bus rather than build an app bus: owned try_publish failures, Crossfire into_async conversion, genuinely async coordinator ingress. Preserve sync audio API and overflow policies.
4. Use lib_bus for independent fanout observers after durable state transitions. Keep DB commands/completions point-to-point; ten panes read one L1, not ten subscriptions. Browser-local dispatch must not spawn blocking threads. Slow observers disconnect and resync rather than silently lose durable intent.
5. Validate native/WASM, real browser storage, queue Full/Closed, shared payload identity and slow subscribers. Record existing structural/clippy debt without allowlist growth. No throughput claims without measurement.

Implemented in the current uncommitted follow-up:

- MessagePack binary payload persistence in native SQLite and browser IndexedDB v3; deterministic binary nonce fingerprints; no JSON storage bridge. Old development stores are rejected until explicit reset.
- `lib_bus` gained owned nonblocking publish/control APIs, Crossfire async sender conversion, async coordinator ingress, and `LocalBus` for thread-free native/WASM fanout with DropNewest/Disconnect policies.
- App runtime exposes shared observer notifications through `LocalBus`; reliable completion/delivery queues remain point-to-point. Notifications are emitted when the UI drains a completion, and share `Arc` metadata without copying message bodies.
- Native app tests: 102 passed; lib_bus tests: 10 passed; WASM app check passed. Browser binary storage tests: 8 passed in actual headless Chrome according to the run evidence.
- Deslop still reports the pre-existing app 3 diagnostics and lib_bus command/publisher cycle plus wide-directory baseline. No allowlist changes.

Still pending before calling the binary protocol refactor complete: move client/server message wire models into `lib_models`, remove app-only `ChatMessageItem` from the wire boundary, design a validated Bytes-backed UTF-8 text type, and connect QUIC `Envelope<Bytes>` ingress directly to the shared model/storage path. No commit for this follow-up yet.

Before: native/browser JSON storage + parallel event queues. After: binary storage behind MessageStorage, shared message policies, existing lib_bus notification fanout with platform execution isolated. Not merely renaming/moving functions, not replacing all command queues with broadcasts.

## Rust storage backend integration — 2026-12-04

- User approved vibraudio-style common API with platform backends. Shared MessageStorage contract and send/ack/cache/history policies now live in message_server/storage.rs; native Cache and browser Database implement it. Execution drivers remain platform-specific.
- MaybeSend/MaybeSync belong to lib_utils::runtime (NOT server-side lib_common). Transport reexports preserve existing import compatibility; app has no new lib_common dependency.
- IndexedDB implementation moved to Rust web-sys, retaining v2 stores, keys and payload format. Legacy production indexed_db.js and its JS-only tests removed after real Rust browser validation. Test-only JS remains for corrupted fixtures and transaction-abort injection.
- Browser tests use lib_utils::test::tokio_target_test. Six portable media tests use the same macro; native scheduler cancellation test remains explicitly native-only.
- Native app: 98 tests passed. lib_transport: 38 passed. lib_utils: 26 passed. WASM app check and full app WASM test compilation passed.
- Actual app WASM test artifact ran in headless Chrome: 8 IndexedDB tests passed, zero failed (migration/reopen/pending/dedup/conflict/concurrency/abort/bounds/corruption). Evidence: target/app-indexed-db-browser/results.json. Earlier isolated harness evidence is superseded by this actual-app run.
- Native app deslop remains the same 3 baseline keys (media camera_stream field-leak, data_manager/store shallow-module). No allowlist growth. Strict app clippy remains blocked by unrelated dependencies; workspace fmt has unrelated existing differences.
- This is not a full native/browser product smoke or a completed UUID generation rollout. No commits. Preserve pre-existing durable sending work.

## Continuation 2026-12-04 — compatibility patch, not final acceptance

- The two failures in prompt.md were already fixed in the starting working copy; targeted schema and cached-latest tests pass.
- Added application Timestamp API to identifiers::new_v7/timestamp, retained Uuid::now_v7 generator and existing nanosecond tuple units. Added millisecond truncation and v4/v7 serde/16-byte/database conversion tests. No mass ID generation replacement or persisted-data rewrite.
- Full native app tests exposed a reproducible lost-ack retry failure: startup recovery could scan a newly submitted send. Native recovery now runs in bounded pages before accepting new commands; the lost-ack test passes afterwards. This delays new history/send work until startup retries complete; browser recovery scheduling has not been changed.
- lib_protocol full tests: 139 passed. Targeted identifiers tests: 11 passed. App suite rerun after fix passed. WASM app cargo check passed; Node query tests passed but real IndexedDB persistence skipped.
- Updated .commands.md with actual startup/reset/recovery flags and browser namespace behavior.
- Strict app clippy still fails in unrelated dependencies (including lib_crypto, camera-direct and lib_sqlx_macro). Workspace fmt check reports existing unrelated formatting differences; only touched Rust files were formatted directly.
- deslop-please app --lang rust --json reports field-leak MediaController::camera_stream and shallow-module data_manager/store. No matched starting-copy baseline established; do not claim new-vs-existing attribution or structural acceptance. Allowlist unchanged. Stop further structural changes pending user approval; no commit.
- Still pending: reviewed generation call-site inventory/migration policy, broad UUID v7 generation rollout, browser recovery parity review and actual browser/package/smoke validation. Current compatibility patch is not full task completion.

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

## Приостановлено по запросу пользователя — обязательные новые требования

Работу остановить; в этом продолжении изменяются только документы. Точка входа для следующей сессии: [../../prompt.md](../../prompt.md).

- Перед дальнейшей доработкой sending перевести генерацию основных entity ID (`MessageId`, `UserId` и аналогичных первичных идентификаторов) на UUID v7 через `now_v7()`. Проверить и nonce/temporary ID policy; не менять nonce между повторными попытками.
- Обновить `crates/libs/lib_protocol/src/identifiers/mod.rs`: API времени идентификаторов должен использовать `lib_utils::time::Timestamp` для генерации/извлечения времени, не выставлять `uuid::Timestamp` как основной прикладной time type. Сохранить UUID payload 16 байт; не добавлять дублирующий timestamp в каждый ID без обоснования. Проверить call sites, serde/SQLx/wire и WASM.
- Сейчас `IdUuid::now_v7()` уже есть, но вызывает `Uuid::now_v7()`, а `new_v7`/`timestamp()` используют re-export `uuid::Timestamp`. `lib_utils::time::Timestamp` имеет микросекундную wire-точность, UUID v7 содержит миллисекунды: документировать потерю субмиллисекундной точности.
- Цель: получать время создания из ID без отдельного поля/lookup и улучшить локальность временно упорядоченных ключей. Это не гарантия глобального серверного порядка, одинаковой точности со всеми timestamp или измеренного ускорения; сохранять server sequence/revision/cursor и правила clock skew.
- Обновить список команд в `../../.commands.md`: новые флаги, описание и примеры; TODO добавлен.
- Приоритет — завершить end-to-end отправку, сохранение, retry/dedup и recovery, затем продолжать прочий рефакторинг.

## Resume here (исторический план; актуальная остановка — в prompt.md)

1. Full native build/check/all-targets, app tests (86), service_framework tests (63 with `lib_transport/rustls_ring,lib_transport/quic`), full WASM check/build, Trunk packaging, and native/actual Chrome startup smoke now PASS; see [VALIDATION](VALIDATION.md) and [smoke evidence](evidence/smoke-followup.txt). Parent is repeating checks/smoke after the final direct-Promise-await change; record that repeat separately. Strict app clippy remains FAIL on unrelated dependencies. Native app deslop is 0; measured WASM app shallow-components target is 1 with unknown comparable baseline, not a proven new violation.
2. Implement portable server errors, epochs/revision merge and before/after/around/opaque-cursor contract without inventing Scylla or a real service.
3. Implement bounded resident/queued bytes, range pins/eviction and pane-open/close registration independent of visibility. Measure geometry/search/staged-file/attachment costs.
4. Add mutations/server ack then durable outbox. Sending/edit/reactions currently remain L1-only.
5. Keep real gateway/service/activities/Scylla and media capability/publish-gating work separately approved.

Current implementation and limitations: [SESSION-RESULT](SESSION-RESULT.md). Consolidated history: [CHANGES](CHANGES.md). Tests/builds remain parent-owned; this documentation pass runs only documentation integrity checks. Startup helpers in `src/startup` are implemented, workspace channel/oneshot uses now use Crossfire (not the unrelated Tower ServiceExt::oneshot), and Promise APIs directly return/await `js_sys::Promise` without a direct wasm-bindgen-futures dependency or manual JsFuture wrapper. No commit was created; a possible future commit requires explicit authorization.
