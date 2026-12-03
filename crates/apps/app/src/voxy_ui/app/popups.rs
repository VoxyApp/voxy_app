//! Popup windows for VoxyApp.
//!
//! Extracted from `app/mod.rs` (Step 2.3 of the deslop-modules plan).
//! These methods mutate `AppState`, `DockTree` and `TabManager` directly,
//! which is why they stay in the `app` module rather than moving to `screens/`.

use egui::Context;

use crate::voxy_ui::ScreenNavAction;
use crate::voxy_ui::ThemePreset;

impl super::VoxyApp {
    pub fn show_preferences_popup(&mut self, _ctx: &Context) -> Option<ThemePreset> {
        voxy_common::alloc_scope!("app::prefs_popup");
        None
    }
    pub fn show_command_palette_popup(&mut self, _ctx: &Context) -> Option<ThemePreset> {
        voxy_common::alloc_scope!("app::cmd_palette");
        None
    }
    pub fn show_search_popup(&mut self, _ctx: &Context) -> Option<ScreenNavAction> {
        voxy_common::alloc_scope!("app::search_popup");
        None
    }
    pub fn show_media_overlay_window(&mut self, _ctx: &Context) {
        voxy_common::alloc_scope!("app::media_overlay");
        // stub
    }
    pub fn show_floating_popup(&mut self, _ctx: &Context) {
        voxy_common::alloc_scope!("app::floating_popup");
        // stub
    }
}
