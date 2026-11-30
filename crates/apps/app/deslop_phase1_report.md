# deslop-please Phase 1: Diagnosis Report

## Baseline
- **53 errors** across the workspace (crates/apps/app + crates/libs/* + crates/services/*)
- Error types: 31 field-leak, 10 module-cycle, 6 tangle, 3 long-file, 2 shallow-module, 1 wide-directory

## Grouped Findings

### 1. Module Cycles (10 errors) — highest priority

| Cycle | Modules | Files touched | Severity |
|-------|---------|---------------|----------|
| `service_framework` | channel, client, command, event, role (5) | 5+ | Critical — 5-way cycle |
| `service_auth` | db, services, state, web (4) | 4+ | Critical — 4-way cycle |
| `service_voice` | orchestrator, role, streams (3) | 3 | High |
| `lib_transport` | error, stream, traits (3) | 3 | High |
| `lib_nats` | error, message, topic (3) | 3 | High |
| `lib_nats` | client, consumer (2) | 2 | Medium |
| `lib_bus` | command, publisher (2) | 2 | Medium |
| `lib_protocol::envelope` | payload, service (2) | 2 | Medium |
| `service_auth::web` | log, middleware (2) | 2 | Medium |
| `app::voxy_ui::dock::dock2` | area, tree (2) | 2 | Low (UI, isolated) |

### 2. Tangles (6 errors) — cross-module circular knowledge

| Tangle | Things | Modules |
|--------|--------|---------|
| `service_framework` | 12 things | 5 modules (channel, client, command, event, role) |
| `service_auth` | 6 things | 6 modules (client_service, oauth2_service, session_service, token_service, user_service, state) |
| `lib_nats` | 3 things | 2 modules (client, consumer) |
| `lib_protocol::state` | 2 things | 2 modules (state, guard) |
| `lib_transport::stream` | 2 things | 2 modules (stream, traits) |
| `service_auth::services` | 6 things | 6 modules |

### 3. Field Leaks (31 errors) — DataManager is the main offender

`DataManager` (in `app/src/voxy_ui/data_manager.rs`, 2351 lines) has **28 public fields** accessed from 1-4 different modules each. The worst:
- `call` — 18 places in 3 modules
- `auth` — 17 places in 2 modules
- `chats` — 11 places in 4 modules
- `servers` — 9 places in 2 modules
- `profile` — 6 places in 2 modules
- `inspected_user` — 6 places in 2 modules
- `file_preview` — 6 places in 2 modules

Other leaks: `SlotState::seq`, `SlotState::rtp_timestamp`, `SlotState::enabled`, `MediaController::camera_stream`.

### 4. Long Files (3 errors)

| File | Lines |
|------|-------|
| `voxy_ui/screens/chat_screen.rs` | 2929 |
| `voxy_ui/screens/ui_kit.rs` | 2916 |
| `voxy_ui/data_manager.rs` | 2351 |

### 5. Shallow Modules (2 errors)

- `app::voxy_ui::components` — 40 of 69 functions exposed
- `app::media` — 8 of 12 functions exposed

### 6. Wide Directory (1 error)

- `service_framework/src/` — 17 entries (>15 limit)

## Proposed Module Boundaries (top 3 priorities)

### Priority 1: `service_framework` — break the 5-module cycle

**Current**: channel ↔ event ↔ role ↔ client ↔ command (all circular)
**Proposed**: Introduce a `ServiceBus` trait + `ServiceEvent` enum that owns the lifecycle. 
- `channel` → becomes a thin transport, only knows `ServiceEvent` (not `role` or `client`)
- `event` → owns `ServiceEvent` and `ServiceRole` (no dependency on `channel`)
- `role` → depends on `event` (for `ServiceRole`) and `command` (for `OrchestratorCommand`), but NOT `channel`
- `client` → depends on `event` and `command`, but NOT `channel` directly
- `command` → owns `OrchestratorCommand`, `ConnectionCommand`; no dependency on `channel`

**Intended abstraction layer**: 
```
event (lowest) → command → role → client → channel (highest, thin shell)
```

**Not doing**: mechanical move of `ConnCmdTx` to `command.rs`. The cycle is structural — `channel` holds `StreamEventRx` which is an `event` type, and `role` holds `StreamEventRx` too. The fix is to make `channel` a parameterized shell that doesn't import `event` types directly.

### Priority 2: `DataManager` — encapsulate 28 leaked fields

**Current**: `DataManager` is a 2351-line god struct with 28 public fields, accessed from `screens/`, `dock/`, `components/`, `messages.rs`.
**Proposed**: Split into narrow interfaces:
- `ChatStore` — owns `chats`, `messages_by_chat`, `selected_chat_id`, `next_msg_id`
- `ServerStore` — owns `servers`, `selected_server_id`, `server_list_collapsed`, `selected_server_channel_id`
- `CallStore` — owns `call`, `joined_voice_channel_id`, `voice_participants`
- `AuthStore` — owns `auth`, `profile`
- `UiStore` — owns `search_context`, `popup_context_rect`, `file_preview`, `notifications`, etc.

`DataManager` becomes a facade that holds these sub-stores and delegates. This is the "narrow interface" approach — not just `pub` → `pub(crate)`.

**Not doing**: just making fields private one-by-one. The field-leak errors are a symptom of the god-object pattern.

### Priority 3: `lib_nats` — break client↔consumer tangle + 3-module cycle

**Current**: `NatsClient` knows `CoreConsumer`/`JsConsumer` and vice versa. Also `error`↔`message`↔`topic` cycle.
**Proposed**: 
- Introduce `ConsumerHandle` trait in `lib_nats::consumer` that `NatsClient` returns (opaque handle, not concrete type)
- `NatsClient::subscribe_raw` returns `impl ConsumerHandle` — consumer module doesn't need to know `NatsClient`
- For the error/message/topic cycle: move `NatsHeaderError` to `error.rs` (it already is), but `message.rs` uses `Error` — introduce a `MessageError` trait or move the error construction into `message.rs`

**Not doing**: moving `JsConsumer::new` to `client.rs`. The tangle is about type knowledge, not file location.

## Before/After Diagram (Priority 1: service_framework)

```
BEFORE (cycle):
  channel ←→ event ←→ role ←→ client ←→ command ←→ channel
  (5-way mutual knowledge)

AFTER (layered):
  event ──────→ command ──→ role ──→ client ──→ channel
  (no back-edges; channel is a thin shell over event/command types)
  
  event: ServiceEvent, ServiceRole (no imports from others)
  command: OrchestratorCommand, ConnectionCommand (imports event)
  role: OrchestratorState, ServiceRole impl (imports event, command)
  client: OrchestratorClient (imports event, command)
  channel: ConnCmdTx, StreamEventRx (parameterized, no concrete imports)
```

## What I am NOT doing

- **Not** just moving functions between files (mechanical moves)
- **Not** adding to `.deslop-please.allow` to silence new errors
- **Not** fixing the `app::voxy_ui::dock::dock2` cycle (isolated UI, low impact)
- **Not** fixing `lib_bus` cycle (2 modules, low fanout)
- **Not** fixing `lib_protocol::envelope` cycle (2 modules, low fanout)
- **Not** splitting long files in this pass (they're symptoms of the god-object pattern; fixing DataManager will naturally reduce `data_manager.rs`)
- **Not** touching `service_auth::web` log↔middleware cycle (2 modules, 1 item each)

## Verification Plan

After each module change:
1. `cargo test -p <affected_crate>`
2. `cargo clippy -- -D warnings`
3. `deslop-please --allow .deslop-please.allow --lang rust` — must show 0 new errors

## Prioritization (per AGENTS.md rules)

Top 3 by: (1) cycles touching most files, (2) fields leaked to most modules, (3) shallow modules with most pub functions.

1. `service_framework` 5-module cycle (touches 5+ files)
2. `DataManager` field leaks (28 fields, up to 4 modules each)
3. `lib_nats` tangle + 3-module cycle (touches 3 files, 3 things in tangle)

These are the only 3 I'll fix in this session. The rest (service_auth 4-cycle, lib_transport, lib_bus, etc.) are deferred.
