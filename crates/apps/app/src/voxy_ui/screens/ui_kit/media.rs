use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, Ui, Vec2,
};

use super::{UiKitState, VoxyTheme, section_card};
use crate::voxy_ui::components::{VoxyButton, voxy_status_tag};
use crate::voxy_ui::theme::Palette;

impl UiKitState {
    pub(crate) fn ui_page_media_telemetry(&mut self, ui: &mut Ui, theme: &VoxyTheme) {
        let total_w = ui.available_width().max(1340.0);
        let gap = 16.0;
        let col_w = (total_w - gap * 2.0) / 3.0;

        ui.allocate_ui_with_layout(
            Vec2::new(total_w, 860.0),
            Layout::left_to_right(Align::TOP),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // Column 1: Media Grid + File Upload Dropzone & Queue
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 860.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Media Grid & Image Picker (Aspect 1:1)",
                            Some("Selected states, hover preview, uploading tile and avatar badges"),
                            |ui| {
                                let tile_w = ((ui.available_width() - 16.0) / 3.0).floor();
                                let tiles = [
                                    ("avatar_main.png", "Selected", theme.accent),
                                    ("board_diagram.jpg", "Preview", theme.text_muted),
                                    ("canvas_v3.png", "Preview", theme.info),
                                    ("Uploading...", "68%", theme.accent),
                                    ("Upload Failed", "File > 10 MB", theme.danger),
                                    ("Loading...", "Skeleton", theme.text_subtle),
                                ];
                                for row in 0..2 {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        for col in 0..3 {
                                            let idx = row * 3 + col;
                                            let (name, badge, col_accent) = tiles[idx];
                                            let selected = self.selected_media_idx == idx;
                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(tile_w, 108.0),
                                                Sense::click(),
                                            );
                                            if resp.clicked() {
                                                self.selected_media_idx = idx;
                                            }
                                            let p = ui.painter();
                                            p.rect_filled(
                                                rect,
                                                theme.radius,
                                                if selected {
                                                    Palette::GREEN_ALPHA_15
                                                } else {
                                                    theme.bg_card
                                                },
                                            );
                                            p.rect_stroke(
                                                rect,
                                                theme.radius,
                                                Stroke::new(
                                                    if selected { 1.5 } else { 1.0 },
                                                    if selected {
                                                        theme.accent
                                                    } else {
                                                        theme.border_subtle
                                                    },
                                                ),
                                                egui::StrokeKind::Inside,
                                            );
                                            p.text(
                                                Pos2::new(rect.center().x, rect.top() + 34.0),
                                                Align2::CENTER_CENTER,
                                                "IMG",
                                                FontId::proportional(22.0),
                                                col_accent,
                                            );
                                            p.text(
                                                Pos2::new(rect.center().x, rect.bottom() - 28.0),
                                                Align2::CENTER_CENTER,
                                                name,
                                                FontId::proportional(11.0),
                                                theme.text_primary,
                                            );
                                            p.text(
                                                Pos2::new(rect.center().x, rect.bottom() - 13.0),
                                                Align2::CENTER_CENTER,
                                                badge,
                                                FontId::proportional(10.0),
                                                col_accent,
                                            );
                                        }
                                    });
                                    ui.add_space(8.0);
                                }
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "File Upload Dropzone & Queue Items",
                            Some("Drag and drop target area and upload status cards"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_default))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(16, 20))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.vertical_centered(|ui| {
                                            ui.label(RichText::new("UP").size(22.0).color(theme.accent));
                                            ui.label(
                                                RichText::new("Drag files here to upload")
                                                    .strong()
                                                    .size(13.5)
                                                    .color(theme.text_highlight),
                                            );
                                            ui.label(
                                                RichText::new("Rust source files, images, logs or audio samples up to 50 MB")
                                                    .size(11.0)
                                                    .color(theme.text_muted),
                                            );
                                        });
                                    });

                                ui.add_space(10.0);
                                super::draw_upload_row(
                                    ui,
                                    theme,
                                    "RS",
                                    "audio_dsp_engine.rs",
                                    "2.4 MB of 5.2 MB • 45%",
                                    Some(0.45),
                                    theme.accent,
                                    "✕",
                                );
                                ui.add_space(6.0);
                                super::draw_upload_row(
                                    ui,
                                    theme,
                                    "SVG",
                                    "network_topology.svg",
                                    "340 KB • Upload complete",
                                    None,
                                    theme.status_online,
                                    "DONE",
                                );
                                ui.add_space(6.0);
                                super::draw_upload_row(
                                    ui,
                                    theme,
                                    "RAW",
                                    "raw_audio_stream.wav",
                                    "Connection reset by peer",
                                    None,
                                    theme.danger,
                                    "RETRY",
                                );
                            },
                        );
                    },
                );

                // Column 2: Bar Chart + Sparkline + Radial Gauges
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 860.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Telemetry Bar Chart (Audio Packet Rate)",
                            Some("Time-series histogram with interactive peak hover tooltip"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Packets Sent / Sec").strong().size(12.5));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("Average: 820 p/s").size(11.5).color(theme.accent));
                                            });
                                        });
                                        ui.add_space(8.0);
                                        let bars = [0.35, 0.52, 0.72, 0.45, 0.95, 0.65, 0.82, 0.58, 0.42, 0.62, 0.76, 0.54];
                                        let (rect, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 130.0),
                                            Sense::hover(),
                                        );
                                        let p = ui.painter();
                                        let gap_b = 6.0;
                                        let bw = ((rect.width() - gap_b * (bars.len() as f32 - 1.0)) / bars.len() as f32).max(6.0);
                                        for (i, &val) in bars.iter().enumerate() {
                                            let bh = rect.height() * val;
                                            let x = rect.left() + i as f32 * (bw + gap_b);
                                            let r = Rect::from_min_size(
                                                Pos2::new(x, rect.bottom() - bh),
                                                Vec2::new(bw, bh),
                                            );
                                            let col = if i == 4 {
                                                theme.accent
                                            } else {
                                                Palette::GREEN_ALPHA_35
                                            };
                                            p.rect_filled(r, CornerRadius::same(4), col);
                                        }
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("10:00").size(10.0).color(theme.text_muted));
                                            ui.add_space(50.0);
                                            ui.label(RichText::new("PEAK").size(10.0).strong().color(theme.accent));
                                            ui.add_space(60.0);
                                            ui.label(RichText::new("10:30").size(10.0).color(theme.text_muted));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("NOW").size(10.0).color(theme.text_muted));
                                            });
                                        });
                                    });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Real-Time Waveform & Sparkline",
                            Some("Continuous audio buffer monitoring with live pulse dot"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Bandwidth Throughput").strong().size(12.5));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("256.0 kbps • Live").size(11.5).color(theme.status_online));
                                            });
                                        });
                                        ui.add_space(6.0);
                                        let pts_norm = [0.45, 0.52, 0.48, 0.62, 0.70, 0.58, 0.65, 0.78, 0.72, 0.84, 0.76, 0.88];
                                        let (rect, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 64.0),
                                            Sense::hover(),
                                        );
                                        let p = ui.painter();
                                        let step = rect.width() / (pts_norm.len() - 1) as f32;
                                        let pts: Vec<Pos2> = pts_norm
                                            .iter()
                                            .enumerate()
                                            .map(|(i, &v)| {
                                                Pos2::new(
                                                    rect.left() + i as f32 * step,
                                                    rect.bottom() - v * rect.height(),
                                                )
                                            })
                                            .collect();
                                        p.add(egui::Shape::line(pts.clone(), Stroke::new(2.0, theme.status_online)));
                                        if let Some(&last) = pts.last() {
                                            p.circle_filled(last, 4.5, theme.status_online);
                                        }
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("−60 sec").size(10.0).color(theme.text_muted));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new("CURRENT").size(10.0).color(theme.text_muted));
                                            });
                                        });
                                    });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Hardware & Network Radial Gauges",
                            Some("Calibrated status arcs: Green (Normal), Blue (Buffer), Amber (Jitter)"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(14))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 28.0;
                                            super::draw_radial_gauge_with_sub(ui, theme, 0.74, "74%", "DSP Core", "1.8 ms latency", theme.status_online);
                                            super::draw_radial_gauge_with_sub(ui, theme, 0.38, "38%", "Ring Buffer", "96 / 256 smp", theme.info);
                                            super::draw_radial_gauge_with_sub(ui, theme, 0.25, "1.2ms", "Net Jitter", "Stable", theme.warning);
                                        });
                                    });
                            },
                        );
                    },
                );

                // Column 3: Voice Note Player + Content Skeletons + Quick Telemetry Cards
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, 860.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = gap;

                        section_card(
                            ui,
                            theme,
                            "Voice Note & Audio Waveform Player",
                            Some("Voice message player bubble with scrub bars and speed pill"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let play_lbl = if self.voice_playing { "Pause" } else { "Play" };
                                            if ui.add(VoxyButton::new(play_lbl).primary().icon()).clicked() {
                                                self.voice_playing = !self.voice_playing;
                                            }
                                            ui.vertical(|ui| {
                                                let bars = [12.0, 20.0, 10.0, 24.0, 16.0, 8.0, 26.0, 18.0, 12.0, 22.0, 14.0, 26.0, 18.0, 10.0, 20.0, 14.0];
                                                let (w_rect, _) = ui.allocate_exact_size(Vec2::new(210.0, 28.0), Sense::hover());
                                                let p = ui.painter();
                                                for (i, &bh) in bars.iter().enumerate() {
                                                    let x = w_rect.left() + i as f32 * 13.0;
                                                    let r = Rect::from_center_size(
                                                        Pos2::new(x + 2.0, w_rect.center().y),
                                                        Vec2::new(3.0, bh),
                                                    );
                                                    let col = if i < 6 { theme.accent } else { theme.border_default };
                                                    p.rect_filled(r, CornerRadius::same(1), col);
                                                }
                                                ui.label(RichText::new("0:42 / 1:30").size(11.0).color(theme.text_muted));
                                            });
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                let speeds = ["1.0×", "1.5×", "2.0×"];
                                                if ui.add(VoxyButton::new(speeds[self.voice_speed_idx]).small()).clicked() {
                                                    self.voice_speed_idx = (self.voice_speed_idx + 1) % speeds.len();
                                                }
                                            });
                                        });
                                    });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Content Skeletons (Placeholder Loaders)",
                            Some("Pre-render pulse shapes for cards, user rows and chat threads"),
                            |ui| {
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            let (c_rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                                            ui.painter().circle_filled(c_rect.center(), 16.0, theme.bg_element);
                                            ui.vertical(|ui| {
                                                let (r1, _) = ui.allocate_exact_size(Vec2::new(140.0, 10.0), Sense::hover());
                                                ui.painter().rect_filled(r1, CornerRadius::same(4), theme.bg_element);
                                                ui.add_space(4.0);
                                                let (r2, _) = ui.allocate_exact_size(Vec2::new(90.0, 8.0), Sense::hover());
                                                ui.painter().rect_filled(r2, CornerRadius::same(4), theme.bg_surface);
                                            });
                                        });
                                    });
                                ui.add_space(8.0);
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        for w in [220.0, 180.0, 130.0] {
                                            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 9.0), Sense::hover());
                                            ui.painter().rect_filled(r, CornerRadius::same(4), theme.bg_element);
                                            ui.add_space(5.0);
                                        }
                                    });
                            },
                        );

                        section_card(
                            ui,
                            theme,
                            "Quick Telemetry Cards (Stats Matrix)",
                            Some("Summary dashboard tiles for room ping, loss and uptime"),
                            |ui| {
                                let tile_w = ((ui.available_width() - 16.0) / 3.0).floor();
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    super::draw_stat_tile(ui, theme, tile_w, "AVG LATENCY", "12 ms", "Optimal P2P", theme.status_online);
                                    super::draw_stat_tile(ui, theme, tile_w, "PACKET LOSS", "0.0 %", "Zero dropouts", theme.status_online);
                                    super::draw_stat_tile(ui, theme, tile_w, "ACTIVE PEERS", "8 / 16", "Mesh connected", theme.info);
                                });
                                ui.add_space(8.0);
                                Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("Audio Pipeline Status: Healthy")
                                                    .size(12.0)
                                                    .color(theme.status_online),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(
                                                    RichText::new("Uptime: 4h 12m")
                                                        .size(11.5)
                                                        .color(theme.text_muted),
                                                );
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
