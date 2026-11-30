# deslop-please app crate — Session Summary (2026-11-30)

## What was done

### 1. Broke `data` ↔ `data_manager` module-cycle

**Root cause**: `data/mock.rs` imported `ChatMessageItem`, `ConvKey`, `ReactionKind`, `ServerItem` from `data_manager`, and `data_manager.rs` imported mock constants from `data::mock`. This created a 2-module cycle.

**Fix**:

- Created `voxy_ui/data/types.rs` — owns all shared UI state types (formerly inline in `data_manager.rs`): `AppScreen`, `ChatMessageItem`, `ChatPreview`, `ConvKey`, `SearchContext`, `ActiveCallState`, etc.
- `data/mock.rs` and `data/message_view.rs` now import from `crate::voxy_ui::data::types` (same module tree — no cycle).
- `voxy_ui/mod.rs` re-exports types from `data::types` instead of `data_manager`.
- `data_manager.rs` (now 336 lines, down from 1918) is a thin facade: `DataManager` struct + `Default` impl + methods. The `SearchContext::title` method moved to `data/types.rs` and takes `&[ChatPreview]` instead of `&DataManager` (removes the `SearchContext` → `DataManager` dependency).

### 2. Broke `dock::area` ↔ `dock::tree` module-cycle

**Root cause**: `tree.rs::insert_near` took `super::area::DropEdge` as a parameter, and `area.rs::render_node` matched on `super::tree::Node`.

**Fix**: Moved `DropEdge` enum and `DropAction` struct from `area.rs` to `node.rs` (a leaf module that neither `area` nor `tree` cyclically depend on). Updated `area.rs` to import `DropEdge` from `super::node`, `tree.rs` to use `super::node::DropEdge`, and `dock/mod.rs` to re-export `DropEdge` from `node`.

### 3. `data_manager.rs` → `data_manager/mod.rs` decomposition (partial)

The god-object `DataManager` (2351 lines, 28 pub fields) is being decomposed. This session:

- Extracted all type definitions to `data/types.rs` (single source of truth).
- The `store/` submodules (`AuthStore`, `CallStore`, `ChatStore`, `ServerStore`, `UiStore`) were already created in a previous session; this session wired `data_manager.rs` to import types from `data::types` instead of defining them inline.
- **Not done**: `DataManager` still has flat `pub` fields (not delegating to `store/` sub-stores). The field-leak fix (making fields private + adding accessor methods) is a follow-up.

## Verification

- `cargo check -p app` — passes (0 errors)
- `deslop-please --lang rust` — `app::voxy_ui` module-cycle: **0 errors** (was 1)
- `app::voxy_ui::dock` module-cycle: **0 errors** (was 1)
- Remaining `app` deslop errors: `shallow-module` (media, components, data) and `long-file` (chat_screen.rs, ui_kit.rs) — pre-existing, lower priority
- Other crates (`lib_bus`, `lib_nats`, `service_framework`, etc.) still have cycles — out of scope for this session

## Files changed

| File                                 | Change                                                                                          |
| ------------------------------------ | ----------------------------------------------------------------------------------------------- |
| `src/voxy_ui/data/mod.rs`            | Added `pub mod types`, re-exports from `data::types`                                            |
| `src/voxy_ui/data/types.rs`          | **NEW** — all shared UI state types (moved from `data_manager.rs`)                              |
| `src/voxy_ui/data/mock.rs`           | Imports from `data::types` instead of `data_manager`                                            |
| `src/voxy_ui/data/message_view.rs`   | Imports from `data::types` instead of `data_manager`                                            |
| `src/voxy_ui/data_manager.rs`        | Reduced from 1918 → 336 lines; types moved out; `SearchContext::title` moved to `data/types.rs` |
| `src/voxy_ui/mod.rs`                 | Re-exports from `data::types` instead of `data_manager`; added `TransferState` re-export        |
| `src/voxy_ui/store/mod.rs`           | Re-exports from `data::types` (not `data_manager`)                                              |
| `src/voxy_ui/store/auth.rs`          | Re-exports `AuthState`, `UserProfile` from `data::types`                                        |
| `src/voxy_ui/store/call.rs`          | Re-exports `ActiveCallState`, `VoiceParticipant` from `data::types`                             |
| `src/voxy_ui/store/chat.rs`          | Re-exports `ChatMessageItem`, `ChatPreview`, etc. from `data::types`                            |
| `src/voxy_ui/store/server.rs`        | Re-exports `ServerChannel`, `ServerItem` from `data::types`                                     |
| `src/voxy_ui/store/ui.rs`            | Re-exports `FilePreviewState`, `InspectedUserPopup`, etc. from `data::types`                    |
| `src/voxy_ui/dock/node.rs`           | **NEW** — `DropEdge` enum + `DropAction` struct moved here                                      |
| `src/voxy_ui/dock/area.rs`           | `DropEdge`/`DropAction` removed; imported from `super::node`                                    |
| `src/voxy_ui/dock/tree.rs`           | `super::area::DropEdge` → `super::node::DropEdge`                                               |
| `src/voxy_ui/dock/mod.rs`            | Re-exports `DropEdge` from `node` instead of `area`                                             |
| `src/voxy_ui/dock/render.rs`         | `crate::voxy_ui::dock::area::DropEdge` → `crate::voxy_ui::dock::node::DropEdge`                 |
| `src/voxy_ui/screens/app_screens.rs` | `dm.search_context.title(dm)` → `dm.search_context.title(&dm.chats)`                            |
| `src/voxy_ui/screens/chat_screen.rs` | Imports from `crate::voxy_ui::` re-exports instead of `data_manager::`                          |
| `src/voxy_ui/screens/app_screens.rs` | Imports from `crate::voxy_ui::` re-exports instead of `data_manager::`                          |
| `src/voxy_ui/screens/voice.rs`       | Imports from `crate::voxy_ui::` re-exports instead of `data_manager::`                          |

## Deferred (per AGENTS.md prioritization: top 3 only)

- `service_framework` 5-module cycle — different crate
- `lib_nats` tangle — different crate
- `lib_transport` cycle — different crate
- `service_auth` cycle — different crate
- `app::media` shallow-module (8/12) — pre-existing, low priority
- `app::voxy_ui::components` shallow-module (40/69) — pre-existing, low priority
- `DataManager` field-leak fix (28 pub fields → private + accessors) — follow-up session
- `chat_screen.rs` / `ui_kit.rs` long-file split — follow-up session
