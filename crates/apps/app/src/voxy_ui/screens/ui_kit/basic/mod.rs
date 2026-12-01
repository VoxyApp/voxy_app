//! Decomposed `ui_page_basic` — split into `controls` (columns 1-2) and `navigation` (columns 3-4).

mod controls;
mod navigation;

use egui::{Align, Layout, Ui, Vec2};

use super::{UiKitState, VoxyTheme};

impl UiKitState {
    pub(crate) fn ui_page_basic(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        let total_w = ui.available_width().max(1360.0);
        let gap = 16.0;
        let col_w = (total_w - gap * 3.0) / 4.0;

        self.ui_page_basic_controls(ui, theme, total_w, gap, col_w);
        self.ui_page_basic_navigation(ui, theme, total_w, gap, col_w);
    }
}
