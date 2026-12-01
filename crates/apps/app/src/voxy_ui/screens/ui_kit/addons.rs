use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Stroke, Ui, Vec2,
};

use super::{UiKitState, VoxyTheme, section_card};
use crate::voxy_ui::components::icons::VoxyIcon;
use crate::voxy_ui::components::{
    VoxyButton, VoxyPillSlider, VoxyTextInput, voxy_kbd, voxy_status_tag, voxy_switch,
    voxy_tree_item,
};
use crate::voxy_ui::theme::Palette;

impl UiKitState {
    pub(crate) fn ui_page_addons_panels(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        let total_w = ui.available_width().max(1340.0);
        let gap = 16.0;
        let col1_w = 600.0;
        let col2_w = 370.0;
        let col3_w = (total_w - col1_w - col2_w - gap * 2.0).max(330.0);

        ui.allocate_ui_with_layout(
            Vec2::new(total_w, 620.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // Column 1: Preferences / Settings Shell (Two-Column Desktop View)
                ui.allocate_ui_with_layout(
                    Vec2::new(col1_w, 620.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        section_card(
                            ui,
                            theme,
                            "Preferences / Settings Shell (Two-Column Desktop View)",
                            Some("Modal layout for Audio/Video, Shortcuts, Canvas and Engine settings"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal_top(|ui| {
                                            let content_w = (ui.available_width() - 195.0).max(260.0);
                                            // Sidebar (strictly top_down so items stack vertically!)
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(175.0, 340.0),
                                                Layout::top_down(Align::Min),
                                                |ui| {
                                                    ui.set_width(175.0);
                                                    ui.label(RichText::new("USER SETTINGS").size(10.0).strong().color(theme.text_muted));
                                                    ui.add_space(4.0);
                                                    if voxy_tree_item(ui, 0, None, VoxyIcon::Settings, "My Account & Keys", self.settings_section == 0, None).clicked() {
                                                        self.settings_section = 0;
                                                    }
                                                    ui.add_space(10.0);
                                                    ui.label(RichText::new("APP SETTINGS").size(10.0).strong().color(theme.text_muted));
                                                    ui.add_space(4.0);
                                                    let sections = [
                                                        (1, VoxyIcon::Mic, "Voice & Audio"),
                                                        (2, VoxyIcon::RectShape, "Infinite Canvas"),
                                                        (3, VoxyIcon::Settings, "Keybindings (Ctrl+K)"),
                                                        (4, VoxyIcon::Server, "WebRTC & Relays"),
                                                        (5, VoxyIcon::Palette, "Theme (Espresso)"),
                                                    ];
                                                    for (idx, ic, lbl) in sections {
                                                        if voxy_tree_item(ui, 0, None, ic, lbl, self.settings_section == idx, None).clicked() {
                                                            self.settings_section = idx;
                                                        }
                                                    }
                                                },
                                            );

                                            ui.separator();

                                            // Content Area with bounded width
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(content_w, 340.0),
                                                Layout::top_down(Align::Min),
                                                |ui| {
                                                    ui.set_width(content_w);
                                                    ui.label(
                                                        RichText::new("Voice & Audio Settings")
                                                            .strong()
                                                            .size(15.0)
                                                            .color(theme.text_highlight),
                                                    );
                                                    ui.label(
                                                        RichText::new("Configure local input hardware, software loopbacks and DSP pipeline")
                                                            .size(11.5)
                                                            .color(theme.text_muted),
                                                    );
                                                    ui.add_space(10.0);

                                                    ui.label(RichText::new("INPUT DEVICE").size(10.0).strong().color(theme.text_muted));
                                                    ui.add_space(4.0);
                                                    let devs = [
                                                        "MacBook Pro Microphone (Built-in CoreAudio)",
                                                        "Shure MV7 USB Podcast Mic",
                                                    ];
                                                    egui::ComboBox::from_id_salt("pref_input_dev")
                                                        .width(ui.available_width())
                                                        .selected_text(devs[self.pref_device])
                                                        .show_ui(ui, |ui| {
                                                            for (i, d) in devs.iter().enumerate() {
                                                                ui.selectable_value(&mut self.pref_device, i, *d);
                                                            }
                                                        });

                                                    ui.add_space(10.0);
                                                    ui.add(VoxyPillSlider::new(
                                                        &mut self.pref_input_vol,
                                                        0.0..=100.0,
                                                        "Input Volume",
                                                    ));

                                                    ui.add_space(10.0);
                                                    super::draw_setting_toggle_row(
                                                        ui,
                                                        theme,
                                                        "Hardware Noise Suppression",
                                                        "Filters background fan, keyboard noise and room reflections",
                                                        &mut self.pref_noise_suppression,
                                                    );
                                                    ui.add_space(6.0);
                                                    super::draw_setting_toggle_row(
                                                        ui,
                                                        theme,
                                                        "Stereo High-Fidelity Audio",
                                                        "Captures 2-channel sound for instruments and DAW streams",
                                                        &mut self.pref_stereo_hifi,
                                                    );

                                                    ui.add_space(12.0);
                                                    ui.separator();
                                                    ui.horizontal(|ui| {
                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                            let _ = ui.add(VoxyButton::new("Apply").primary().small());
                                                            let _ = ui.add(VoxyButton::new("Reset").small());
                                                        });
                                                    });
                                                },
                                            );
                                        });
                                    });
                            },
                        );
                    },
                );

                // Column 2: Message Quick Action Bar + Accordions
                ui.allocate_ui_with_layout(
                    Vec2::new(col2_w, 620.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Message Quick Action Bar (Hover Overlay)",
                            Some("Floating bar anchored to the top-right corner of a chat message"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_default))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            for emo in ["+1", "Fire", "Fav", "+"] {
                                                let _ = ui.add(VoxyButton::new(emo).ghost().small());
                                            }
                                            ui.separator();
                                            for act in ["Reply", "Pin", "...", "Del"] {
                                                let _ = ui.add(VoxyButton::new(act).ghost().small());
                                            }
                                        });
                                    });

                                ui.add_space(14.0);
                                ui.label(
                                    RichText::new("REACTION PILLS UNDER MESSAGE")
                                        .size(10.0)
                                        .strong()
                                        .color(theme.text_muted),
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let reactions = ["+1", "Fire", "Top"];
                                    for (idx, emo) in reactions.iter().enumerate() {
                                        let active = self.selected_reaction == idx;
                                        let label = format!("{emo}  {}", self.reaction_counts[idx]);
                                        let btn = if active {
                                            VoxyButton::new(label).primary().small()
                                        } else {
                                            VoxyButton::new(label).small()
                                        };
                                        if ui.add(btn).clicked() {
                                            if active {
                                                self.reaction_counts[idx] =
                                                    self.reaction_counts[idx].saturating_sub(1);
                                            } else {
                                                self.reaction_counts[idx] += 1;
                                            }
                                            self.selected_reaction = idx;
                                        }
                                    }
                                    let _ = ui.add(VoxyButton::new("+").small());
                                });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Collapsible Sections / Accordions",
                            Some("Expandable parameter groups for developer settings"),
                            |ui| {
                                // Accordion 1
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let arrow = if self.acc_jitter_open { "v" } else { ">" };
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(format!(
                                                            "{arrow}  Advanced WebRTC Jitter Buffer"
                                                        ))
                                                        .strong()
                                                        .size(12.5)
                                                        .color(theme.text_highlight),
                                                    )
                                                    .fill(Color32::TRANSPARENT)
                                                    .stroke(Stroke::NONE),
                                                )
                                                .clicked()
                                            {
                                                self.acc_jitter_open = !self.acc_jitter_open;
                                            }
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("Expanded").size(11.0).color(theme.accent));
                                            });
                                        });
                                        if self.acc_jitter_open {
                                            ui.separator();
                                            ui.label(
                                                RichText::new("Minimum frame queue delay for bad packet retransmission.")
                                                    .size(11.5)
                                                    .color(theme.text_muted),
                                            );
                                            ui.add_space(6.0);
                                            Frame::new()
                                                .fill(theme.bg_element)
                                                .corner_radius(CornerRadius::same(6))
                                                .inner_margin(Margin::symmetric(8, 5))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(RichText::new("Min Delay: 20 ms • Max Delay: 120 ms").size(11.5));
                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                            ui.label(RichText::new("Adaptive").size(11.0).color(theme.accent));
                                                        });
                                                    });
                                                });
                                        }
                                    });

                                ui.add_space(8.0);
                                // Accordion 2
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let arrow = if self.acc_wgpu_open { "v" } else { ">" };
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(format!(
                                                            "{arrow}  Hardware Acceleration Pipeline (wgpu)"
                                                        ))
                                                        .strong()
                                                        .size(12.5)
                                                        .color(theme.text_primary),
                                                    )
                                                    .fill(Color32::TRANSPARENT)
                                                    .stroke(Stroke::NONE),
                                                )
                                                .clicked()
                                            {
                                                self.acc_wgpu_open = !self.acc_wgpu_open;
                                            }
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("Metal / Vulkan").size(11.0).color(theme.text_muted));
                                            });
                                        });
                                        if self.acc_wgpu_open {
                                            ui.separator();
                                            ui.label(
                                                RichText::new("Zero-copy texture upload enabled for 60 FPS screen share.")
                                                    .size(11.5)
                                                    .color(theme.text_muted),
                                            );
                                        }
                                    });
                            },
                        );
                    },
                );

                // Column 3: Splitters, Scrollbars, Color Swatch Bar
                ui.allocate_ui_with_layout(
                    Vec2::new(col3_w, 620.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Panel Splitters & Resize Handles",
                            Some("Vertical / Horizontal column dividing rails"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("VERTICAL SPLITTER").size(9.5).strong().color(theme.text_muted));
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            super::draw_splitter_preview(ui, theme, false, "Default");
                                            ui.add_space(16.0);
                                            super::draw_splitter_preview(ui, theme, true, "Dragging");
                                        });
                                    });
                                    ui.add_space(16.0);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("HORIZONTAL SPLITTER").size(9.5).strong().color(theme.text_muted));
                                        ui.add_space(24.0);
                                        let (r, _) = ui.allocate_exact_size(Vec2::new(110.0, 12.0), Sense::hover());
                                        let p = ui.painter();
                                        p.line_segment([Pos2::new(r.left(), r.center().y), Pos2::new(r.right(), r.center().y)], Stroke::new(2.0, theme.border_default));
                                        p.rect_filled(Rect::from_center_size(r.center(), Vec2::new(24.0, 6.0)), CornerRadius::same(3), theme.accent);
                                        ui.add_space(4.0);
                                        ui.label(RichText::new("Bottom Drawer").size(11.0).color(theme.text_muted));
                                    });
                                });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Minimal System Scrollbars",
                            Some("Thin 4px & 6px tracks matching Endless aesthetic"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    super::draw_scrollbar_preview(ui, theme, 4.0, "4px SLIM", theme.border_default);
                                    ui.add_space(24.0);
                                    super::draw_scrollbar_preview(ui, theme, 6.0, "6px HOVER", theme.accent);
                                    ui.add_space(24.0);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("HORIZONTAL TRACK").size(9.5).strong().color(theme.text_muted));
                                        ui.add_space(16.0);
                                        let (r, _) = ui.allocate_exact_size(Vec2::new(120.0, 6.0), Sense::hover());
                                        ui.painter().rect_filled(r, CornerRadius::same(3), theme.bg_element);
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(Pos2::new(r.left() + 24.0, r.top()), Vec2::new(48.0, 6.0)),
                                            CornerRadius::same(3),
                                            theme.accent,
                                        );
                                        ui.add_space(6.0);
                                        ui.label(RichText::new("Code View Scroll").size(11.0).color(theme.text_muted));
                                    });
                                });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Canvas Color Swatch Bar",
                            Some("Palette strip for drawing tool, notes and node coloring"),
                            |ui| {
                                let swatches = [
                                    Palette::GREEN_500,
                                    Palette::GREEN_300,
                                    Palette::BLUE_500,
                                    Palette::PURPLE_500,
                                    Palette::AMBER_500,
                                    Palette::RED_500,
                                    Palette::WHITE,
                                    Palette::GRAY_500,
                                ];
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            for (i, col) in swatches.iter().enumerate() {
                                                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                                if resp.clicked() {
                                                    self.selected_swatch = i;
                                                }
                                                let p = ui.painter();
                                                p.circle_filled(rect.center(), 9.0, *col);
                                                if self.selected_swatch == i {
                                                    p.circle_stroke(rect.center(), 11.5, Stroke::new(1.5, theme.text_highlight));
                                                }
                                            }
                                        });
                                    });
                            },
                        );
                    },
                );
            },
        );
    }
}
