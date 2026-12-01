# Refactoring Progress: deslop-modules

## Current Phase: Phase 3 — Execute (IN PROGRESS)

### Step 1.1 — Break `data::types` ↔ `components`/`theme` cycle

**Status:** DONE ✓
**Changes:**

- `src/voxy_ui/data/types.rs` — `TransferState` moved here from `media_telemetry.rs`; `ReactionKind::icon()` and `ReactionKind::accent()` removed
- `src/voxy_ui/components/media_telemetry.rs` — `TransferState` re-exported from `data::types`; `WaveformStyle`/`TelemetryHealth` made `pub`
- `src/voxy_ui/screens/chat_screen/message_feed/reactions.rs` — `ReactionVisual` struct + `ReactionKind::visual()` method added
- `src/voxy_ui/screens/chat_screen/message_feed/bubble.rs` — updated to use `kind.visual(theme)`
- `src/voxy_ui/data/mod.rs` + `src/voxy_ui/mod.rs` — re-exports updated

**Verification:** `cargo check -p app` ✓, `cargo test -p app` 39 passed ✓

### Step 2.1 — Deduplicate `DataManager` ↔ `MessageViewStore`

**Status:** DONE ✓
**Changes:**

- `src/voxy_ui/data_manager/mod.rs` — 10 public methods replaced with thin delegates
- `src/voxy_ui/data_manager/store/message_view.rs` — internal methods now take `&mut ChatStore`/`&mut ServerStore`

**Verification:** `cargo check -p app` ✓, `cargo test -p app` 39 passed ✓

### Step 2.3 — Decompose monoliths

**Status:** DONE ✓
**Changes:**

- `src/voxy_ui/app/popups.rs` (NEW) — 5 popup stub methods extracted from `app/mod.rs`
- `src/voxy_ui/app/mod.rs` — `mod popups;` added; popup impl block removed
- `src/voxy_ui/screens/ui_kit/basic/` (NEW) — `mod.rs`, `controls.rs`, `navigation.rs`; the 1148-LOC `basic.rs` file deleted
- `src/voxy_ui/components/screen_share/models.rs` (NEW) — data types extracted from `dialog.rs` (`Quality`, `VideoSourceKind`, `VideoSourceEntry`, `AudioTrack`, `AudioMode`, `AudioMix`, `ScreenAudioSettings`, `VideoPlan`, `ScreenSharePlan`)
- `src/voxy_ui/components/screen_share/dialog.rs` — now only contains UI code (`ScreenShareDialogExp`, `DialogAction`, `draw_*` functions); imports models from `models.rs`
- `src/voxy_ui/components/screen_share/mod.rs` — `mod models;` added

**Verification:** `cargo check -p app` ✓, `cargo test -p app` 39 passed ✓

### Step 3.1 — Move `voxy_icon_button` / `voxy_section_card` to `components/`

**Status:** NOT NEEDED — these functions don't exist in the codebase (plan was aspirational)

### Step 3.2 — Split `screen_share/dialog.rs` into models + dialog

**Status:** DONE ✓ (merged into Step 2.3 above — same extraction)

## Verification

- `cargo check -p app` — passes ✓
- `cargo test -p app` — passes ✓ (39 passed)
- `cargo clippy -p app` — app crate clean; dependency warnings pre-existing ✓
- `deslop-please --allow .deslop-please.allow --lang rust` — pending

## Targets

- linux, windows, wasm32-unknown-unknown
- `cargo check` runs only as `-p app` (not `--all-targets`)
