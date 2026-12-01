//! Column 3 & 4 of `ui_page_basic`: Toasts, Command Palette, Canvas Toolbar,
//! Editor Tabs, Context Menu, Option Cards, File Tree, Data Table, DatePicker.

use egui::{Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

use super::super::section_card;
use super::{UiKitState, VoxyTheme};
use crate::voxy_ui::components::icons::VoxyIcon;
use crate::voxy_ui::components::{
    VoxyButton, VoxyTextInput, voxy_kbd, voxy_option_card, voxy_role_pill, voxy_segmented_tabs,
    voxy_status_tag, voxy_tree_item,
};
use crate::voxy_ui::theme::Palette;

impl UiKitState {
    pub(crate) fn ui_page_basic_navigation(&mut self, ui: &mut Ui, theme: &VoxyTheme, total_w: f32, gap: f32, col_w: f32) {
        ui.allocate_ui_with_layout(
            Vec2::new(total_w, 1180.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // --- COLUMN 3: Toasts, Command Palette, Canvas Toolbar, Tabs, Context Menu ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;
                        self.basic_column3_toasts(ui, theme);
                        self.basic_column3_palette(ui, theme);
                        self.basic_column3_canvas(ui, theme);
                        self.basic_column3_tabs(ui, theme);
                        self.basic_column3_context_menu(ui, theme);
                    },
                );

                // --- COLUMN 4: Option Cards, File Tree, Data Table, DatePicker ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;
                        self.basic_column4_option_cards(ui, theme);
                        self.basic_column4_file_tree(ui, theme);
                        self.basic_column4_data_table(ui, theme);
                        self.basic_column4_datepicker(ui, theme);
                    },
                );
            },
        );
    }

    fn basic_column3_toasts(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Toasts & Popover Notifications", Some("Success, Warning, Critical and Info"), |ui| {
            ui.label("toasts placeholder");
        });
    }

    fn basic_column3_palette(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Command Palette (⌘K)", None, |ui| {
            ui.label("palette placeholder");
        });
    }

    fn basic_column3_canvas(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Canvas Floating Toolbar & Cursors", None, |ui| {
            ui.label("canvas placeholder");
        });
    }

    fn basic_column3_tabs(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Editor Tabs", None, |ui| {
            ui.label("tabs placeholder");
        });
    }

    fn basic_column3_context_menu(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Desktop Context Menu", None, |ui| {
            ui.label("context menu placeholder");
        });
    }

    fn basic_column4_option_cards(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Selectable Option Cards", None, |ui| {
            ui.label("option cards placeholder");
        });
    }

    fn basic_column4_file_tree(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "File Tree Hierarchy (Explorer)", None, |ui| {
            ui.label("file tree placeholder");
        });
    }

    fn basic_column4_data_table(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "Telemetry Data Table", None, |ui| {
            ui.label("data table placeholder");
        });
    }

    fn basic_column4_datepicker(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        section_card(ui, theme, "DatePicker (Range & Event Markers)", None, |ui| {
            ui.label("datepicker placeholder");
        });
    }
}
