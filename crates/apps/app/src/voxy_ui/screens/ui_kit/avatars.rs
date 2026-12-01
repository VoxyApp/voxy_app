use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};

use super::{UiKitState, VoxyTheme, section_card};
use crate::voxy_ui::components::icons::VoxyIcon;
use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, voxy_avatar_group, voxy_kbd, voxy_presence_avatar,
    voxy_role_pill, voxy_segmented_tabs, voxy_status_tag, voxy_unread_badge,
};
use crate::voxy_ui::theme::Palette;

impl UiKitState {
    pub(crate) fn ui_page_avatars_ide(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        let total_w = ui.available_width().max(1220.0);
        let gap = 16.0;
        let left_w = 430.0;
        let right_w = (total_w - left_w - gap).max(740.0);

        ui.allocate_ui_with_layout(
            Vec2::new(total_w, 860.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // Left Column: Avatars + Role Badges & Tooltips
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, 860.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Avatars & Presence States",
                            Some("Sizes: 48px, 36px, 28px, 20px • Status: Speaking, Online, Muted, Idle"),
                            |ui| {
                                ui.label(RichText::new("48PX PROFILE").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 18.0;
                                    for (init, st, lbl) in [
                                        ("AS", PresenceStatus::Speaking, "SPEAKING"),
                                        ("DEV", PresenceStatus::Online, "ONLINE"),
                                        ("IK", PresenceStatus::Muted, "MUTED"),
                                        ("ML", PresenceStatus::Away, "AWAY"),
                                        ("ЛО", PresenceStatus::Offline, "OFFLINE"),
                                    ] {
                                        ui.vertical(|ui| {
                                            voxy_presence_avatar(ui, init, 46.0, st);
                                            ui.add_space(4.0);
                                            ui.label(RichText::new(lbl).size(9.5).color(theme.text_muted));
                                        });
                                    }
                                });

                                ui.add_space(10.0);
                                ui.label(RichText::new("36PX CHAT & 28PX ROW").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 16.0;
                                    voxy_presence_avatar(ui, "AS", 34.0, PresenceStatus::Speaking);
                                    voxy_presence_avatar(ui, "DEV", 34.0, PresenceStatus::Online);
                                    voxy_presence_avatar(ui, "IK", 26.0, PresenceStatus::Muted);
                                    voxy_presence_avatar(ui, "A", 20.0, PresenceStatus::Online);
                                    ui.label(RichText::new("inline tag").size(12.0).color(theme.text_muted));
                                });

                                ui.add_space(10.0);
                                ui.label(RichText::new("COLLABORATIVE PEER STACK").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    voxy_avatar_group(
                                        ui,
                                        &[
                                            ("AS", PresenceStatus::Speaking),
                                            ("IK", PresenceStatus::Online),
                                            ("ML", PresenceStatus::Online),
                                            ("OV", PresenceStatus::Away),
                                            ("KP", PresenceStatus::Online),
                                            ("DB", PresenceStatus::Online),
                                            ("AN", PresenceStatus::Online),
                                        ],
                                        30.0,
                                        3,
                                    );
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new("7 connected to voice canvas")
                                            .size(12.0)
                                            .color(theme.text_muted),
                                    );
                                });

                                ui.add_space(10.0);
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            voxy_presence_avatar(ui, "AS", 28.0, PresenceStatus::Online);
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new("artem_dev")
                                                        .strong()
                                                        .size(13.0)
                                                        .color(theme.text_highlight),
                                                );
                                                ui.label(
                                                    RichText::new("Rust Engine Maintainer")
                                                        .size(11.0)
                                                        .color(theme.text_muted),
                                                );
                                            });
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                voxy_status_tag(ui, "ONLINE", theme.status_online);
                                            });
                                        });
                                    });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Role Badges & Hotkey Tooltips",
                            Some("User permission tags and rich contextual hover hints"),
                            |ui| {
                                ui.label(RichText::new("COMMUNITY ROLE PILLS").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    voxy_role_pill(ui, "OWNER", Palette::AMBER_500);
                                    voxy_role_pill(ui, "ADMIN", Palette::RED_500);
                                    voxy_role_pill(ui, "MOD", Palette::BLUE_500);
                                    voxy_role_pill(ui, "GUEST", Palette::GRAY_500);
                                    voxy_role_pill(ui, "BOT", Palette::PURPLE_500);
                                });

                                ui.add_space(10.0);
                                ui.label(RichText::new("AUDIO & NETWORK TELEMETRY PILLS").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    voxy_status_tag(ui, "Direct P2P", theme.status_online);
                                    voxy_status_tag(ui, "256 kbps", theme.info);
                                    voxy_status_tag(ui, "48.0 kHz", theme.text_primary);
                                    voxy_status_tag(ui, "LOSSLESS", theme.accent);
                                });

                                ui.add_space(10.0);
                                ui.label(RichText::new("HOVER TOOLTIPS WITH SHORTCUTS").size(10.0).strong().color(theme.text_muted));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    Frame::new()
                                        .fill(theme.bg_card)
                                        .stroke(Stroke::new(1.0, theme.border_default))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::symmetric(10, 6))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new("Mute microphone").size(12.0));
                                                voxy_kbd(ui, "⌥M");
                                            });
                                        });
                                    Frame::new()
                                        .fill(theme.bg_card)
                                        .stroke(Stroke::new(1.0, theme.border_default))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::symmetric(10, 6))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new("Toggle Screen Share").size(12.0));
                                                voxy_kbd(ui, "⌥S");
                                            });
                                        });
                                });

                                ui.add_space(10.0);
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("WebRTC Direct Mesh Channel")
                                                    .strong()
                                                    .size(13.0)
                                                    .color(theme.text_highlight),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                voxy_status_tag(ui, "CONNECTED", theme.status_online);
                                            });
                                        });
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new("End-to-end encrypted packet stream routed directly between peers without middle relay servers.")
                                                .size(11.5)
                                                .color(theme.text_muted),
                                        );
                                        ui.separator();
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Packets: 1.4k/s").size(11.0).color(theme.text_muted));
                                            ui.label(RichText::new("• Loss: 0.0%").size(11.0).color(theme.text_muted));
                                            ui.label(RichText::new("• RTT: 12 ms").size(11.0).color(theme.text_muted));
                                            ui.label(RichText::new("• Opus 256k").size(11.0).color(theme.text_muted));
                                        });
                                    });
                            },
                        );
                    },
                );

                // Right Column: Rust Code Editor & Diff Engine
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, 860.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        section_card(
                            ui,
                            theme,
                            "Rust Code Editor & Diff Engine (Desktop IDE Shell)",
                            Some("Syntax highlighted code view with line numbers, Git modifications (+ / M / -) and status bar"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_canvas)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(0))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        // Top tab bar
                                        Frame::new()
                                            .fill(theme.bg_surface)
                                            .inner_margin(Margin::symmetric(10, 6))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    voxy_segmented_tabs(
                                                        ui,
                                                        &mut self.active_ide_tab,
                                                        &[
                                                            (0, "mixer.rs", None),
                                                            (1, "pipeline.rs", None),
                                                            (2, "Cargo.toml", None),
                                                        ],
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            voxy_unread_badge(ui, 3, false);
                                                            voxy_status_tag(ui, "git: main", theme.accent);
                                                        },
                                                    );
                                                });
                                            });

                                        // Code lines with diff gutter
                                        let code_lines: [(usize, Option<char>, &str, Color32); 22] = [
                                            (1, None, "// Multi-source peer audio mixer and WebRTC frame buffer dispatcher", theme.text_muted),
                                            (2, None, "use std::sync::Arc;", theme.info),
                                            (3, None, "use wgpu::{util::DeviceExt, Buffer, Device, Queue};", theme.info),
                                            (4, None, "", theme.text_primary),
                                            (5, None, "pub struct AudioPipeline {", theme.text_highlight),
                                            (6, Some('+'), "    staging_buffer: Buffer,", theme.status_online),
                                            (7, Some('+'), "    sample_rate: u32,", theme.status_online),
                                            (8, None, "    channel_count: usize,", theme.text_primary),
                                            (9, None, "}", theme.text_highlight),
                                            (10, None, "", theme.text_primary),
                                            (11, None, "impl AudioPipeline {", theme.text_highlight),
                                            (12, None, "    pub fn new(device: &Device, rate: u32) -> Self {", theme.accent_light),
                                            (13, Some('~'), "        let buffer_size = (rate as u64) * 2 * 4;", theme.warning),
                                            (14, None, "        let staging = device.create_buffer_init(&wgpu::BufferInitDescriptor {", theme.text_primary),
                                            (15, None, "            label: Some(\"Voice Staging Ring\"),", theme.accent_muted),
                                            (16, None, "            contents: &vec![0u8; buffer_size as usize],", theme.text_primary),
                                            (17, None, "            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,", theme.text_primary),
                                            (18, None, "        });", theme.text_primary),
                                            (19, Some('-'), "        // Legacy synchronous ring lock removed", theme.danger),
                                            (20, None, "        Self { staging_buffer: staging, sample_rate: rate, channel_count: 2 }", theme.text_primary),
                                            (21, None, "    }", theme.text_highlight),
                                            (22, None, "}", theme.text_highlight),
                                        ];

                                        Frame::new()
                                            .fill(theme.bg_canvas)
                                            .inner_margin(Margin::symmetric(12, 10))
                                            .show(ui, |ui| {
                                                for (ln, diff, code, col) in code_lines {
                                                    let row_bg = match diff {
                                                        Some('+') => Palette::GREEN_ALPHA_15,
                                                        Some('-') => Palette::RED_ALPHA_20,
                                                        Some('~') => Palette::WHITE_ALPHA_05,
                                                        _ => Color32::TRANSPARENT,
                                                    };
                                                    Frame::new()
                                                        .fill(row_bg)
                                                        .inner_margin(Margin::symmetric(4, 2))
                                                        .show(ui, |ui| {
                                                            ui.set_width(ui.available_width());
                                                            ui.horizontal(|ui| {
                                                                ui.add_sized(
                                                                    [28.0, 18.0],
                                                                    egui::Label::new(
                                                                        RichText::new(format!("{ln:>2}"))
                                                                            .monospace()
                                                                            .size(12.0)
                                                                            .color(theme.text_muted),
                                                                    ),
                                                                );
                                                                let marker = diff.map(|c| c.to_string()).unwrap_or_else(|| " ".into());
                                                                ui.add_sized(
                                                                    [16.0, 18.0],
                                                                    egui::Label::new(
                                                                        RichText::new(marker)
                                                                            .monospace()
                                                                            .strong()
                                                                            .size(12.0)
                                                                            .color(col),
                                                                    ),
                                                                );
                                                                ui.label(
                                                                    RichText::new(code)
                                                                        .monospace()
                                                                        .size(12.5)
                                                                        .color(col),
                                                                );
                                                            });
                                                        });
                                                }
                                            });

                                        // Bottom Status Bar
                                        Frame::new()
                                            .fill(theme.bg_surface)
                                            .inner_margin(Margin::symmetric(12, 6))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    voxy_status_tag(ui, "git: main*", theme.accent);
                                                    ui.label(RichText::new("+2 ~1 -1").monospace().size(11.5).color(theme.text_muted));
                                                    ui.add_space(12.0);
                                                    voxy_kbd(ui, "Commit Changes (⌘K)");
                                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                        ui.label(RichText::new("Rust (rust-analyzer)").size(11.5).color(theme.text_muted));
                                                        ui.label(RichText::new("UTF-8 •").size(11.5).color(theme.text_muted));
                                                        ui.label(RichText::new("Spaces: 4 •").size(11.5).color(theme.text_muted));
                                                        ui.label(RichText::new("Ln 14, Col 28 •").monospace().size(11.5).color(theme.text_primary));
                                                    });
                                                });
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
