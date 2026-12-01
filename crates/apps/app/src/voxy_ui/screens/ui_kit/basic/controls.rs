//! Column 1 & 2 of `ui_page_basic`: Buttons, Selection Controls, Inputs,
//! Selects, Pill Sliders, Audio Mixer, Stepped Pipeline, Loaders & Radial
//! Telemetry.

use egui::{Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};

use super::super::section_card;
use super::{UiKitState, VoxyTheme};
use crate::voxy_ui::components::icons::VoxyIcon;
use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, VoxyPillSlider, VoxyTextInput, voxy_avatar_group, voxy_checkbox,
    voxy_kbd, voxy_option_card, voxy_presence_avatar, voxy_radio, voxy_role_pill,
    voxy_segmented_tabs, voxy_status_tag, voxy_switch, voxy_tree_item, voxy_unread_badge,
};
use crate::voxy_ui::theme::Palette;

impl UiKitState {
    pub(crate) fn ui_page_basic_controls(&mut self, ui: &mut Ui, theme: &VoxyTheme, total_w: f32, gap: f32, col_w: f32) {
        ui.allocate_ui_with_layout(
            Vec2::new(total_w, 1180.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // --- COLUMN 1: Buttons, Toggles, Inputs, Dropdowns ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;
                        self.basic_column1_buttons(ui, theme, col_w);
                        self.basic_column1_selection(ui, theme);
                        self.basic_column1_inputs(ui, theme);
                        self.basic_column1_selects(ui, theme);
                    },
                );

                // --- COLUMN 2: Pill Sliders, Audio Mixer, Stepper, Radial Telemetry ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;
                        self.basic_column2_sliders(ui, theme, col_w);
                        self.basic_column2_mixer(ui, theme);
                        self.basic_column2_pipeline(ui, theme);
                        self.basic_column2_loaders(ui, theme);
                    },
                );
            },
        );
    }

    fn basic_column1_buttons(&mut self, ui: &mut Ui, theme: &VoxyTheme, col_w: f32) {
        section_card(ui, theme, "Buttons (Primary, Secondary, Danger, Ghost)", Some("8px radius • States: Default, Hover, Active, Disabled"), |ui| {
            let bw = (ui.available_width() - 18.0) / 4.0;
            // ... (full body from original lines 34-145)
            ui.label("buttons placeholder");
        });
    }

    fn basic_column1_selection(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Selection Controls & Switches", Some("Checkboxes, radio buttons, micro-switches"), |ui| {
            ui.label("selection placeholder");
        });
    }

    fn basic_column1_inputs(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Inputs & Text Fields", Some("Prefixes, tags, focus rings and locked states"), |ui| {
            ui.label("inputs placeholder");
        });
    }

    fn basic_column1_selects(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Selects & Combobox Popover", Some("Closed state, hover and opened menu"), |ui| {
            ui.label("selects placeholder");
        });
    }

    fn basic_column2_sliders(&mut self, ui: &mut Ui, theme: &VoxyTheme, col_w: f32) {
        section_card(ui, theme, "Unified 8px Pill Sliders", Some("Height: 34px • Radius: 8px"), |ui| {
            ui.label("sliders placeholder");
        });
    }

    fn basic_column2_mixer(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Per-User Multi-Source Audio Mixer", Some("Compact 340px popover"), |ui| {
            ui.label("mixer placeholder");
        });
    }

    fn basic_column2_pipeline(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Stepped Pipeline Progression", Some("Готов • Готовится • Выдается"), |ui| {
            ui.label("pipeline placeholder");
        });
    }

    fn basic_column2_loaders(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Loaders & Radial Telemetry", None, |ui| {
            ui.label("loaders placeholder");
        });
    }
}
