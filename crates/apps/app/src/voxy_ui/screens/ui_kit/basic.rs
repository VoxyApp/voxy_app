use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};

use super::{UiKitState, VoxyTheme, section_card};
use crate::voxy_ui::components::icons::VoxyIcon;
use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, VoxyPillSlider, VoxyTextInput, voxy_avatar_group, voxy_checkbox,
    voxy_kbd, voxy_option_card, voxy_presence_avatar, voxy_radio, voxy_role_pill,
    voxy_segmented_tabs, voxy_status_tag, voxy_switch, voxy_tree_item, voxy_unread_badge,
};
use crate::voxy_ui::theme::Palette;

impl UiKitState {
    pub(crate) fn ui_page_basic(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        let total_w = ui.available_width().max(1360.0);
        let gap = 16.0;
        let col_w = (total_w - gap * 3.0) / 4.0;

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

                        // 1. Buttons
                        section_card(
                            ui,
                            theme,
                            "Buttons (Primary, Secondary, Danger, Ghost)",
                            Some("8px radius • States: Default, Hover, Active, Disabled"),
                            |ui| {
                                let bw = (ui.available_width() - 18.0) / 4.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let _ = ui.add(
                                        VoxyButton::new("Confirm")
                                            .primary()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Hover")
                                            .primary()
                                            .force_hover()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Active")
                                            .primary()
                                            .force_active()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Disabled")
                                            .primary()
                                            .enabled(false)
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let _ = ui.add(
                                        VoxyButton::new("Surface").min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Hover")
                                            .force_hover()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Focus")
                                            .force_focus()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Locked")
                                            .enabled(false)
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let _ = ui.add(
                                        VoxyButton::new("Delete")
                                            .danger()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Hover")
                                            .danger()
                                            .force_hover()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Quiet")
                                            .danger_subtle()
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                    let _ = ui.add(
                                        VoxyButton::new("Disabled")
                                            .danger()
                                            .enabled(false)
                                            .min_size(Vec2::new(bw, 32.0)),
                                    );
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let _ = ui.add(VoxyButton::new("Ghost").ghost());
                                    let _ = ui.add(VoxyButton::new("Hover").ghost().force_hover());
                                    let _ = ui.add(VoxyButton::new("X").icon());
                                    let _ = ui.add(VoxyButton::new("OK").primary().icon());
                                    voxy_status_tag(ui, "CONNECTED", theme.status_online);
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("DEFAULT").size(9.5).color(theme.text_muted),
                                    );
                                    ui.add_space(28.0);
                                    ui.label(
                                        RichText::new("HOVER").size(9.5).color(theme.text_muted),
                                    );
                                    ui.add_space(26.0);
                                    ui.label(
                                        RichText::new("ACTIVE / FOCUS")
                                            .size(9.5)
                                            .color(theme.text_muted),
                                    );
                                    ui.add_space(16.0);
                                    ui.label(
                                        RichText::new("DISABLED").size(9.5).color(theme.text_muted),
                                    );
                                });
                            },
                        );

                        // 2. Selection Controls & Switches
                        section_card(
                            ui,
                            theme,
                            "Selection Controls & Switches",
                            Some("Checkboxes, radio buttons, micro-switches"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    voxy_checkbox(ui, &mut self.check_off, "Off");
                                    ui.add_space(12.0);
                                    voxy_checkbox(ui, &mut self.check_on, "Active");
                                    ui.add_space(12.0);
                                    voxy_checkbox(ui, &mut self.check_soft, "Soft");
                                    ui.add_space(12.0);
                                    ui.add_enabled_ui(false, |ui| {
                                        let mut locked = true;
                                        voxy_checkbox(ui, &mut locked, "Locked");
                                    });
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    if voxy_radio(ui, self.radio_choice == 0, "Radio Off").clicked()
                                    {
                                        self.radio_choice = 0;
                                    }
                                    ui.add_space(14.0);
                                    if voxy_radio(ui, self.radio_choice == 1, "Radio Active")
                                        .clicked()
                                    {
                                        self.radio_choice = 1;
                                    }
                                    ui.add_space(14.0);
                                    ui.add_enabled_ui(false, |ui| {
                                        voxy_radio(ui, false, "Disabled");
                                    });
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    voxy_switch(ui, &mut self.switch_off);
                                    ui.label("Off");
                                    ui.add_space(16.0);
                                    voxy_switch(ui, &mut self.switch_on);
                                    ui.label("Enabled");
                                    ui.add_space(16.0);
                                    ui.add_enabled_ui(false, |ui| {
                                        let mut dis = false;
                                        voxy_switch(ui, &mut dis);
                                        ui.label("Locked");
                                    });
                                });
                                ui.add_space(12.0);
                                voxy_segmented_tabs(
                                    ui,
                                    &mut self.seg_tab,
                                    &[
                                        (0, "Chat", None),
                                        (1, "Canvas", None),
                                        (2, "Code View", None),
                                    ],
                                );
                            },
                        );

                        // 3. Inputs & Text Fields
                        section_card(
                            ui,
                            theme,
                            "Inputs & Text Fields",
                            Some("Prefixes, tags, focus rings and locked states"),
                            |ui| {
                                VoxyTextInput::new(&mut self.search_query)
                                    .search()
                                    .placeholder("Search channels, rooms, docs...")
                                    .show(ui);
                                ui.add_space(8.0);
                                VoxyTextInput::new(&mut self.path_query)
                                    .placeholder("rust-audio-core/")
                                    .show(ui);
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    voxy_status_tag(ui, "#audio", theme.accent);
                                    VoxyTextInput::new(&mut self.tag_query)
                                        .placeholder("buffer latency")
                                        .show(ui);
                                });
                                ui.add_space(8.0);
                                ui.add_enabled_ui(false, |ui| {
                                    let mut locked_tok = "Hardware-locked room token".to_string();
                                    VoxyTextInput::new(&mut locked_tok).show(ui);
                                });
                            },
                        );

                        // 4. Selects & Combobox Popover
                        section_card(
                            ui,
                            theme,
                            "Selects & Combobox Popover",
                            Some("Closed state, hover and opened menu"),
                            |ui| {
                                ui.label(
                                    RichText::new("AUDIO DRIVER")
                                        .size(10.0)
                                        .strong()
                                        .color(theme.text_muted),
                                );
                                ui.add_space(4.0);
                                let drivers = [
                                    "CoreAudio (MacBook Pro)",
                                    "BlackHole 16ch Loopback",
                                    "Universal Audio Apollo (USB)",
                                ];
                                egui::ComboBox::from_id_salt("guideline_driver_select")
                                    .width(ui.available_width())
                                    .selected_text(drivers[self.selected_driver])
                                    .show_ui(ui, |ui| {
                                        for (i, d) in drivers.iter().enumerate() {
                                            ui.selectable_value(&mut self.selected_driver, i, *d);
                                        }
                                    });

                                ui.add_space(10.0);
                                // Static opened popover preview matching screenshot
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_default))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let opts = [
                                            ("CoreAudio (Default 2ch)", "✓", true),
                                            ("BlackHole 16ch Loopback", "Virtual", false),
                                            ("Universal Audio Apollo (USB)", "8ch", false),
                                        ];
                                        for (idx, (name, meta, active)) in opts.iter().enumerate() {
                                            let row_bg = if *active {
                                                Palette::GREEN_ALPHA_15
                                            } else if idx == 2 {
                                                theme.bg_element
                                            } else {
                                                Color32::TRANSPARENT
                                            };
                                            Frame::new()
                                                .fill(row_bg)
                                                .corner_radius(CornerRadius::same(6))
                                                .inner_margin(Margin::symmetric(8, 6))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(*name).size(12.5).color(
                                                                if *active {
                                                                    theme.text_highlight
                                                                } else {
                                                                    theme.text_primary
                                                                },
                                                            ),
                                                        );
                                                        ui.with_layout(
                                                            Layout::right_to_left(Align::Center),
                                                            |ui| {
                                                                ui.label(
                                                                    RichText::new(*meta)
                                                                        .size(11.0)
                                                                        .color(if *active {
                                                                            theme.accent
                                                                        } else {
                                                                            theme.text_muted
                                                                        }),
                                                                );
                                                            },
                                                        );
                                                    });
                                                });
                                        }
                                    });
                            },
                        );
                    },
                );

                // --- COLUMN 2: Pill Sliders, Audio Mixer, Stepper, Radial Telemetry ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        // 1. Unified 8px Pill Sliders
                        section_card(
                            ui,
                            theme,
                            "Unified 8px Pill Sliders",
                            Some("Height: 34px • Radius: 8px • Subtle non-distracting indicators"),
                            |ui| {
                                ui.add(VoxyPillSlider::new(
                                    &mut self.slider_master,
                                    0.0..=100.0,
                                    "Master Output",
                                ));
                                ui.add_space(6.0);
                                ui.add(
                                    VoxyPillSlider::new(
                                        &mut self.slider_mic,
                                        0.0..=100.0,
                                        "Input Mic Gain",
                                    )
                                    .fill_color(theme.accent_muted),
                                );
                                ui.add_space(6.0);
                                ui.add(VoxyPillSlider::new(
                                    &mut self.slider_buffer,
                                    0.0..=100.0,
                                    "Buffer Frame Latency",
                                ));
                                ui.add_space(6.0);
                                ui.add(
                                    VoxyPillSlider::new(
                                        &mut self.slider_battery,
                                        0.0..=100.0,
                                        "Battery Level",
                                    )
                                    .fill_color(theme.warning),
                                );
                                ui.add_space(6.0);
                                let mut bitrate = 256.0;
                                ui.add(
                                    VoxyPillSlider::new(
                                        &mut bitrate,
                                        0.0..=256.0,
                                        "Opus Bitrate (Max)",
                                    )
                                    .suffix(" kbps"),
                                );
                                ui.add_space(6.0);
                                let mut locked_val = 30.0;
                                ui.add(
                                    VoxyPillSlider::new(
                                        &mut locked_val,
                                        0.0..=100.0,
                                        "Hardware Echo Filter",
                                    )
                                    .enabled(false),
                                );
                            },
                        );

                        // 2. Per-User Multi-Source Audio Mixer
                        section_card(
                            ui,
                            theme,
                            "Per-User Multi-Source Audio Mixer",
                            Some("Compact 340px popover with retained mute volume"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    voxy_presence_avatar(ui, "AS", 28.0, PresenceStatus::Online);
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("artem_dev")
                                                    .strong()
                                                    .size(13.0)
                                                    .color(theme.text_highlight),
                                            );
                                            voxy_role_pill(ui, "HOST", Palette::AMBER_500);
                                        });
                                        ui.label(
                                            RichText::new("3 streams online • 12ms")
                                                .size(11.0)
                                                .color(theme.text_muted),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.add(VoxyButton::new("Mute All").small()).clicked() {
                                            let all_m = self.mixer_muted.iter().all(|&m| m);
                                            for m in &mut self.mixer_muted {
                                                *m = !all_m;
                                            }
                                        }
                                    });
                                });
                                ui.separator();

                                let tracks =
                                    ["Voice (Mic)", "Screen / App", "Music / DAW", "Soundboard"];
                                for (i, name) in tracks.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        let w = (ui.available_width() - 34.0).max(100.0);
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(w, 34.0),
                                            Layout::top_down(Align::Min),
                                            |ui| {
                                                ui.add(
                                                    VoxyPillSlider::new(
                                                        &mut self.mixer_vols[i],
                                                        0.0..=100.0,
                                                        *name,
                                                    )
                                                    .enabled(!self.mixer_muted[i]),
                                                );
                                            },
                                        );
                                        let icon = if self.mixer_muted[i] { "X" } else { "M" };
                                        let btn = if self.mixer_muted[i] {
                                            VoxyButton::new(icon).danger().small()
                                        } else {
                                            VoxyButton::new(icon).small()
                                        };
                                        if ui.add(btn).clicked() {
                                            self.mixer_muted[i] = !self.mixer_muted[i];
                                        }
                                    });
                                    ui.add_space(4.0);
                                }

                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("STEREO PAN")
                                            .size(10.5)
                                            .strong()
                                            .color(theme.text_muted),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        voxy_segmented_tabs(
                                            ui,
                                            &mut self.stereo_pan,
                                            &[(0, "L", None), (1, "CENTER", None), (2, "R", None)],
                                        );
                                    });
                                });
                            },
                        );

                        // 3. Stepped Pipeline Progression
                        section_card(
                            ui,
                            theme,
                            "Stepped Pipeline Progression",
                            Some("Готов • Готовится • Выдается"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    voxy_status_tag(ui, "✓ Готов (Verified)", theme.status_online);
                                    voxy_status_tag(ui, "⏳ Готовится", theme.accent);
                                    voxy_status_tag(ui, "3 Выдается", theme.text_muted);
                                });
                            },
                        );

                        // 4. Loaders & Radial Telemetry
                        section_card(ui, theme, "Loaders & Radial Telemetry", None, |ui| {
                            ui.horizontal(|ui| {
                                super::draw_radial_gauge(
                                    ui,
                                    theme,
                                    0.74,
                                    "74%",
                                    "DSP CPU",
                                    theme.status_online,
                                );
                                ui.add_space(24.0);
                                super::draw_radial_gauge(ui, theme, 0.38, "38%", "RAM Cache", theme.info);
                                ui.add_space(24.0);
                                super::draw_radial_gauge(
                                    ui,
                                    theme,
                                    0.22,
                                    "1.2ms",
                                    "Jitter",
                                    theme.warning,
                                );
                            });
                        });
                    },
                );

                // --- COLUMN 3: Toasts, Command Palette, Canvas Toolbar, Tabs, Context Menu ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        // 1. Toasts & Popover Notifications
                        section_card(
                            ui,
                            theme,
                            "Toasts & Popover Notifications",
                            Some("Success, Warning, Critical and Info"),
                            |ui| {
                                super::draw_guideline_toast(
                                    ui,
                                    theme,
                                    theme.status_online,
                                    "Audio Stream Synced",
                                    "CoreAudio buffer initialized at 256 smp.",
                                );
                                ui.add_space(6.0);
                                super::draw_guideline_toast(
                                    ui,
                                    theme,
                                    theme.warning,
                                    "Buffer Spike",
                                    "Latency spike detected: 142 ms RTT.",
                                );
                                ui.add_space(6.0);
                                super::draw_guideline_toast(
                                    ui,
                                    theme,
                                    theme.danger,
                                    "Connection Terminated",
                                    "QUIC handshake timed out.",
                                );
                                ui.add_space(8.0);
                                ui.horizontal_wrapped(|ui| {
                                    voxy_kbd(ui, "Mute mic ⌘M");
                                    voxy_role_pill(ui, "OWNER", Palette::AMBER_500);
                                    voxy_role_pill(ui, "ADMIN", Palette::RED_500);
                                    voxy_role_pill(ui, "MOD", Palette::BLUE_500);
                                    voxy_role_pill(ui, "GUEST", Palette::GRAY_500);
                                });
                            },
                        );

                        // 2. Command Palette (⌘K)
                        section_card(ui, theme, "Command Palette (⌘K)", None, |ui| {
                            Frame::new()
                                .fill(theme.bg_card)
                                .stroke(Stroke::new(1.0, theme.border_default))
                                .corner_radius(theme.radius)
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    VoxyTextInput::new(&mut self.cmd_query)
                                        .search()
                                        .placeholder("Type a command...")
                                        .show(ui);
                                    ui.add_space(6.0);
                                    let cmds = [
                                        ("Mute Microphone (Toggle)", "⇧⌘M", true),
                                        ("Mute All Participants", "⌥A", false),
                                        ("Jump to #general-voice", "Room", false),
                                        ("Audio Telemetry Dashboard", "⌘,", false),
                                    ];
                                    for (title, key, selected) in cmds {
                                        Frame::new()
                                            .fill(if selected {
                                                Palette::GREEN_ALPHA_15
                                            } else {
                                                Color32::TRANSPARENT
                                            })
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(Margin::symmetric(8, 5))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(title).size(12.5).color(
                                                            if selected {
                                                                theme.text_highlight
                                                            } else {
                                                                theme.text_primary
                                                            },
                                                        ),
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            voxy_kbd(ui, key);
                                                        },
                                                    );
                                                });
                                            });
                                    }
                                });
                        });

                        // 3. Canvas Floating Toolbar & Cursors
                        section_card(ui, theme, "Canvas Floating Toolbar & Cursors", None, |ui| {
                            Frame::new()
                                .fill(theme.bg_card)
                                .stroke(Stroke::new(1.0, theme.border_subtle))
                                .corner_radius(theme.radius)
                                .inner_margin(Margin::same(6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        for (idx, ic) in
                                            ["Ptr", "Pan", "Box", "Arc", "T"].iter().enumerate()
                                        {
                                            let b = if self.active_canvas_tool == idx {
                                                VoxyButton::new(*ic).primary().small()
                                            } else {
                                                VoxyButton::new(*ic).ghost().small()
                                            };
                                            if ui.add(b).clicked() {
                                                self.active_canvas_tool = idx;
                                            }
                                        }
                                        ui.separator();
                                        ui.label(RichText::new("100%").size(12.0));
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let snap_btn = if self.snap_to_grid {
                                                    VoxyButton::new("SNAP TO GRID")
                                                        .primary()
                                                        .small()
                                                } else {
                                                    VoxyButton::new("SNAP TO GRID").small()
                                                };
                                                if ui.add(snap_btn).clicked() {
                                                    self.snap_to_grid = !self.snap_to_grid;
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(8.0);
                            // Dotted canvas preview with live multiplayer cursors
                            let (c_rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 120.0),
                                Sense::hover(),
                            );
                            let p = ui.painter();
                            p.rect_filled(c_rect, theme.radius, theme.bg_canvas);
                            p.rect_stroke(
                                c_rect,
                                theme.radius,
                                Stroke::new(1.0, theme.border_subtle),
                                StrokeKind::Inside,
                            );
                            // Grid dots
                            let mut gx = c_rect.left() + 20.0;
                            while gx < c_rect.right() - 10.0 {
                                let mut gy = c_rect.top() + 20.0;
                                while gy < c_rect.bottom() - 10.0 {
                                    p.circle_filled(Pos2::new(gx, gy), 1.2, theme.border_default);
                                    gy += 28.0;
                                }
                                gx += 36.0;
                            }
                            super::draw_cursor_tag(
                                p,
                                c_rect.min + Vec2::new(32.0, 22.0),
                                "artem_dev",
                                theme.accent,
                            );
                            super::draw_cursor_tag(
                                p,
                                c_rect.min + Vec2::new(150.0, 62.0),
                                "ilya_core • Moving audio node...",
                                theme.info,
                            );
                        });

                        // 4. Editor Tabs
                        section_card(ui, theme, "Editor Tabs", None, |ui| {
                            voxy_segmented_tabs(
                                ui,
                                &mut self.active_editor_tab,
                                &[
                                    (0, "mixer.rs", None),
                                    (1, "pipeline.rs", None),
                                    (2, "Board Canvas", None),
                                ],
                            );
                        });

                        // 5. Desktop Context Menu
                        section_card(ui, theme, "Desktop Context Menu", None, |ui| {
                            Frame::new()
                                .fill(theme.bg_card)
                                .stroke(Stroke::new(1.0, theme.border_default))
                                .corner_radius(theme.radius)
                                .inner_margin(Margin::same(6))
                                .show(ui, |ui| {
                                    ui.set_width(230.0);
                                    let items = [
                                        ("Reply in Thread", "⌘R", false, false),
                                        ("Copy Code Reference", "⌘C", true, false),
                                        ("Pin to Voice Channel", "⌘P", false, false),
                                        ("Focus on Live Canvas", ">", false, false),
                                        ("Delete Stream Item", "⌫", false, true),
                                    ];
                                    for (lbl, key, hovered, danger) in items {
                                        Frame::new()
                                            .fill(if hovered {
                                                theme.bg_element
                                            } else {
                                                Color32::TRANSPARENT
                                            })
                                            .corner_radius(CornerRadius::same(5))
                                            .inner_margin(Margin::symmetric(8, 4))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(RichText::new(lbl).size(12.0).color(
                                                        if danger {
                                                            theme.danger
                                                        } else {
                                                            theme.text_primary
                                                        },
                                                    ));
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui.label(
                                                                RichText::new(key)
                                                                    .size(11.0)
                                                                    .color(theme.text_muted),
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                    }
                                });
                        });
                    },
                );

                // --- COLUMN 4: Option Cards, File Tree, Data Table, DatePicker ---
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 1180.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        // 1. Selectable Option Cards
                        section_card(ui, theme, "Selectable Option Cards", None, |ui| {
                            ui.horizontal(|ui| {
                                if super::voxy_option_card(
                                    ui,
                                    self.selected_option_card == 0,
                                    "Ultra Lossless",
                                    "256 kbps • Stereo",
                                    "Opus raw audio fidelity.",
                                )
                                .clicked()
                                {
                                    self.selected_option_card = 0;
                                }
                                if super::voxy_option_card(
                                    ui,
                                    self.selected_option_card == 1,
                                    "Balanced Voice",
                                    "96 kbps • Mono",
                                    "Bandwidth saving mode.",
                                )
                                .clicked()
                                {
                                    self.selected_option_card = 1;
                                }
                            });
                        });

                        // 2. File Tree Hierarchy (Explorer)
                        section_card(ui, theme, "File Tree Hierarchy (Explorer)", None, |ui| {
                            Frame::new()
                                .fill(theme.bg_card)
                                .stroke(Stroke::new(1.0, theme.border_subtle))
                                .corner_radius(theme.radius)
                                .inner_margin(Margin::same(6))
                                .show(ui, |ui| {
                                    if super::voxy_tree_item(
                                        ui,
                                        0,
                                        Some(self.tree_src_open),
                                        crate::voxy_ui::components::icons::VoxyIcon::Folder,
                                        "src/",
                                        false,
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.tree_src_open = !self.tree_src_open;
                                    }
                                    if self.tree_src_open {
                                        if super::voxy_tree_item(
                                            ui,
                                            1,
                                            Some(self.tree_audio_open),
                                            crate::voxy_ui::components::icons::VoxyIcon::Folder,
                                            "audio/",
                                            false,
                                            None,
                                        )
                                        .clicked()
                                        {
                                            self.tree_audio_open = !self.tree_audio_open;
                                        }
                                        if self.tree_audio_open {
                                            if super::voxy_tree_item(
                                                ui,
                                                2,
                                                None,
                                                crate::voxy_ui::components::icons::VoxyIcon::File,
                                                "mixer.rs  (34 KB)",
                                                self.tree_selected == 0,
                                                None,
                                            )
                                            .clicked()
                                            {
                                                self.tree_selected = 0;
                                            }
                                            if super::voxy_tree_item(
                                                ui,
                                                2,
                                                None,
                                                crate::voxy_ui::components::icons::VoxyIcon::File,
                                                "pipeline.rs  [M]",
                                                self.tree_selected == 1,
                                                None,
                                            )
                                            .clicked()
                                            {
                                                self.tree_selected = 1;
                                            }
                                        }
                                        let _ = super::voxy_tree_item(
                                            ui,
                                            1,
                                            Some(false),
                                            crate::voxy_ui::components::icons::VoxyIcon::Folder,
                                            "net/  (4 items)",
                                            false,
                                            None,
                                        );
                                    }
                                    if super::voxy_tree_item(
                                        ui,
                                        0,
                                        None,
                                        crate::voxy_ui::components::icons::VoxyIcon::File,
                                        "Cargo.toml  [U]",
                                        self.tree_selected == 2,
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.tree_selected = 2;
                                    }
                                    if super::voxy_tree_item(
                                        ui,
                                        0,
                                        None,
                                        crate::voxy_ui::components::icons::VoxyIcon::File,
                                        "README.md",
                                        self.tree_selected == 3,
                                        None,
                                    )
                                    .clicked()
                                    {
                                        self.tree_selected = 3;
                                    }
                                });
                        });

                        // 3. Telemetry Data Table
                        section_card(ui, theme, "Telemetry Data Table", None, |ui| {
                            Frame::new()
                                .fill(theme.bg_card)
                                .stroke(Stroke::new(1.0, theme.border_subtle))
                                .corner_radius(theme.radius)
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.add_sized(
                                            [150.0, 16.0],
                                            egui::Label::new(
                                                RichText::new("PEER")
                                                    .size(10.5)
                                                    .strong()
                                                    .color(theme.text_muted),
                                            ),
                                        );
                                        ui.add_sized(
                                            [60.0, 16.0],
                                            egui::Label::new(
                                                RichText::new("RTT")
                                                    .size(10.5)
                                                    .strong()
                                                    .color(theme.text_muted),
                                            ),
                                        );
                                        ui.add_sized(
                                            [60.0, 16.0],
                                            egui::Label::new(
                                                RichText::new("RATE")
                                                    .size(10.5)
                                                    .strong()
                                                    .color(theme.text_muted),
                                            ),
                                        );
                                        ui.label(
                                            RichText::new("STATUS")
                                                .size(10.5)
                                                .strong()
                                                .color(theme.text_muted),
                                        );
                                    });
                                    ui.separator();
                                    let peers = [
                                        (
                                            "client_01 (Host)",
                                            "2 ms",
                                            "256 k",
                                            "LIVE",
                                            theme.status_online,
                                        ),
                                        (
                                            "peer_remote_94",
                                            "12 ms",
                                            "192 k",
                                            "LIVE",
                                            theme.status_online,
                                        ),
                                        ("mobile_5g_guest", "84 ms", "64 k", "WARN", theme.warning),
                                        ("bot_recorder", "—", "0 k", "DOWN", theme.danger),
                                    ];
                                    for (peer, rtt, rate, st, col) in peers {
                                        ui.horizontal(|ui| {
                                            ui.add_sized(
                                                [150.0, 22.0],
                                                egui::Label::new(RichText::new(peer).size(12.0)),
                                            );
                                            ui.add_sized(
                                                [60.0, 22.0],
                                                egui::Label::new(
                                                    RichText::new(rtt).monospace().size(12.0),
                                                ),
                                            );
                                            ui.add_sized(
                                                [60.0, 22.0],
                                                egui::Label::new(
                                                    RichText::new(rate).monospace().size(12.0),
                                                ),
                                            );
                                            voxy_status_tag(ui, st, col);
                                        });
                                        ui.add_space(3.0);
                                    }
                                    ui.separator();
                                    ui.label(
                                        RichText::new("Showing 4 of 4 active peers")
                                            .size(11.0)
                                            .color(theme.text_muted),
                                    );
                                });
                        });

                        // 4. DatePicker (Range & Event Markers)
                        section_card(
                            ui,
                            theme,
                            "DatePicker (Range & Event Markers)",
                            None,
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("October 2026")
                                            .strong()
                                            .size(13.5)
                                            .color(theme.text_highlight),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let _ = ui.add(VoxyButton::new(">").small());
                                        let _ = ui.add(VoxyButton::new("<").small());
                                    });
                                });
                                ui.add_space(6.0);
                                let days_hdr = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
                                let cell_w = (ui.available_width() / 7.0).floor();
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    for d in days_hdr {
                                        ui.add_sized(
                                            [cell_w, 18.0],
                                            egui::Label::new(
                                                RichText::new(d).size(10.0).color(theme.text_muted),
                                            ),
                                        );
                                    }
                                });

                                let weeks: [[(u32, bool); 7]; 4] = [
                                    [
                                        (28, false),
                                        (29, false),
                                        (30, false),
                                        (1, true),
                                        (2, true),
                                        (3, true),
                                        (4, true),
                                    ],
                                    [
                                        (5, true),
                                        (6, true),
                                        (7, true),
                                        (8, true),
                                        (9, true),
                                        (10, true),
                                        (11, true),
                                    ],
                                    [
                                        (12, true),
                                        (13, true),
                                        (14, true),
                                        (15, true),
                                        (16, true),
                                        (17, true),
                                        (18, true),
                                    ],
                                    [
                                        (19, true),
                                        (20, true),
                                        (21, true),
                                        (22, true),
                                        (23, true),
                                        (24, true),
                                        (25, true),
                                    ],
                                ];

                                for week in weeks {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 0.0;
                                        for (day, in_month) in week {
                                            let in_range = in_month
                                                && day >= self.selected_day_start
                                                && day <= self.selected_day_end;
                                            let is_edge = in_month
                                                && (day == self.selected_day_start
                                                    || day == self.selected_day_end);
                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(cell_w, 26.0),
                                                Sense::click(),
                                            );
                                            if resp.clicked() && in_month {
                                                self.selected_day_start = day;
                                                self.selected_day_end = (day + 3).min(25);
                                            }
                                            let p = ui.painter();
                                            if is_edge {
                                                p.rect_filled(
                                                    rect.shrink(2.0),
                                                    CornerRadius::same(6),
                                                    theme.accent,
                                                );
                                            } else if in_range {
                                                p.rect_filled(
                                                    rect.shrink2(Vec2::new(0.0, 2.0)),
                                                    CornerRadius::ZERO,
                                                    Palette::GREEN_ALPHA_20,
                                                );
                                            } else if in_month && day == 7 {
                                                p.rect_stroke(
                                                    rect.shrink(2.0),
                                                    CornerRadius::same(6),
                                                    Stroke::new(1.0, theme.border_default),
                                                    StrokeKind::Inside,
                                                );
                                            }
                                            let col = if is_edge {
                                                theme.text_highlight
                                            } else if in_month {
                                                theme.text_primary
                                            } else {
                                                theme.text_subtle
                                            };
                                            p.text(
                                                rect.center(),
                                                Align2::CENTER_CENTER,
                                                day.to_string(),
                                                FontId::proportional(12.0),
                                                col,
                                            );
                                        }
                                    });
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Oct {} – {} ({} days selected)",
                                            self.selected_day_start,
                                            self.selected_day_end,
                                            self.selected_day_end - self.selected_day_start + 1
                                        ))
                                        .size(11.5)
                                        .color(theme.text_muted),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let _ = ui.add(VoxyButton::new("Apply").primary().small());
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
