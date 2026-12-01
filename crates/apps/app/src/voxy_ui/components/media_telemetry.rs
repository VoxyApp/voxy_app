use crate::voxy_ui::components::icons::{paint_icon, VoxyIcon};
use crate::voxy_ui::components::VoxyButton;
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Response, Sense, Stroke, Ui,
    Vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WaveformStyle {
    /// Симметричные капсулы спектра (как в Telegram / Discord Voice)
    SymmetricBars,
    /// Плавная осциллограмма реального времени с заполнением (GPU/DSP стиль)
    SmoothOscilloscope,
    /// Сегментированный индикатор с пиковым маркером (Studio Peak Meter)
    StudioPeakMeter,
}

/// Современный визуализатор звуковой волны с 3 режимами отображения
pub(crate) fn voxy_audio_waveform(
    ui: &mut Ui,
    samples: &[f32],
    style: WaveformStyle,
    active: bool,
    height: f32,
) -> Response {
    let theme = VoxyTheme::current(ui);
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, theme.radius, theme.bg_element);
        painter.rect_stroke(
            rect,
            theme.radius,
            Stroke::new(1.0, theme.border_subtle),
            egui::StrokeKind::Inside,
        );

        let inner = rect.shrink2(Vec2::new(10.0, 6.0));
        let count = samples.len().max(1);

        match style {
            WaveformStyle::SymmetricBars => {
                let gap = 3.0;
                let bar_w =
                    ((inner.width() - gap * (count as f32 - 1.0)) / count as f32).clamp(2.5, 6.0);
                let total_bars_w = count as f32 * bar_w + (count as f32 - 1.0) * gap;
                let start_x = inner.center().x - total_bars_w * 0.5;
                let cy = inner.center().y;

                for (i, &s) in samples.iter().enumerate() {
                    let amp = if active { s.clamp(0.08, 1.0) } else { 0.08 };
                    let bh = (inner.height() * amp).max(3.0);
                    let x = start_x + i as f32 * (bar_w + gap);
                    let bar_rect = Rect::from_center_size(
                        Pos2::new(x + bar_w * 0.5, cy),
                        Vec2::new(bar_w, bh),
                    );
                    let col = if !active {
                        theme.border_default
                    } else if amp > 0.85 {
                        theme.danger
                    } else if amp > 0.65 {
                        theme.accent_light
                    } else {
                        theme.accent
                    };
                    painter.rect_filled(bar_rect, CornerRadius::same((bar_w * 0.5) as u8), col);
                }
            }
            WaveformStyle::SmoothOscilloscope => {
                let cy = inner.center().y;
                painter.line_segment(
                    [Pos2::new(inner.left(), cy), Pos2::new(inner.right(), cy)],
                    Stroke::new(1.0, theme.border_subtle),
                );

                if samples.len() >= 2 {
                    let step = inner.width() / (samples.len() - 1) as f32;
                    let mut top_pts = Vec::with_capacity(samples.len());
                    for (i, &s) in samples.iter().enumerate() {
                        let amp = if active { s.clamp(0.0, 1.0) } else { 0.03 };
                        let x = inner.left() + i as f32 * step;
                        let y = cy - amp * (inner.height() * 0.46);
                        top_pts.push(Pos2::new(x, y));
                    }
                    let line_col = if active {
                        theme.status_online
                    } else {
                        theme.text_muted
                    };
                    painter.add(egui::Shape::line(
                        top_pts.clone(),
                        Stroke::new(2.0, line_col),
                    ));

                    let bot_pts: Vec<Pos2> = top_pts
                        .iter()
                        .map(|p| Pos2::new(p.x, cy + (cy - p.y) * 0.65))
                        .collect();
                    painter.add(egui::Shape::line(
                        bot_pts,
                        Stroke::new(1.2, Palette::GREEN_ALPHA_35),
                    ));
                }
            }
            WaveformStyle::StudioPeakMeter => {
                let segs = 28;
                let gap = 2.5;
                let seg_w = ((inner.width() - gap * (segs as f32 - 1.0)) / segs as f32).max(2.0);
                let avg = if active {
                    samples
                        .iter()
                        .copied()
                        .fold(0.0_f32, f32::max)
                        .clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let active_segs = (avg * segs as f32).round() as usize;

                for i in 0..segs {
                    let x = inner.left() + i as f32 * (seg_w + gap);
                    let seg_rect = Rect::from_min_size(
                        Pos2::new(x, inner.top()),
                        Vec2::new(seg_w, inner.height()),
                    );
                    let ratio = i as f32 / segs as f32;
                    let color = if i >= active_segs {
                        theme.bg_surface
                    } else if ratio > 0.85 {
                        theme.danger
                    } else if ratio > 0.65 {
                        theme.warning
                    } else {
                        theme.status_online
                    };
                    painter.rect_filled(seg_rect, CornerRadius::same(2), color);
                }
            }
        }
    }

    resp
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TelemetryHealth {
    Good,
    Warn,
    Critical,
}

pub(crate) fn voxy_telemetry_card(
    ui: &mut Ui,
    metric_name: &str,
    value_text: &str,
    health: TelemetryHealth,
    history: &[f32],
) -> Response {
    let theme = VoxyTheme::current(ui);
    let color = match health {
        TelemetryHealth::Good => theme.status_online,
        TelemetryHealth::Warn => theme.warning,
        TelemetryHealth::Critical => theme.danger,
    };

    Frame::new()
        .fill(theme.bg_card)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(140.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(metric_name)
                        .size(11.5)
                        .color(theme.text_muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(value_text)
                            .monospace()
                            .strong()
                            .size(12.5)
                            .color(color),
                    );
                });
            });

            if history.len() >= 2 {
                ui.add_space(6.0);
                let (spark_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
                if ui.is_rect_visible(spark_rect) {
                    let min_v = history.iter().copied().fold(f32::INFINITY, f32::min);
                    let max_v = history.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                    let span = (max_v - min_v).max(1e-3);
                    let step_x = spark_rect.width() / (history.len() - 1) as f32;

                    let points: Vec<Pos2> = history
                        .iter()
                        .enumerate()
                        .map(|(i, &v)| {
                            let norm = ((v - min_v) / span).clamp(0.0, 1.0);
                            Pos2::new(
                                spark_rect.left() + i as f32 * step_x,
                                spark_rect.bottom() - 2.0 - norm * (spark_rect.height() - 4.0),
                            )
                        })
                        .collect();

                    ui.painter()
                        .add(egui::Shape::line(points, Stroke::new(1.75, color)));
                }
            }
        })
        .response
}

pub(crate) fn voxy_vu_meter(ui: &mut Ui, level: f32, segments: usize) -> Response {
    let theme = VoxyTheme::current(ui);
    let segs = segments.max(8);
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let gap = 2.0;
        let seg_w = ((rect.width() - gap * (segs as f32 - 1.0)) / segs as f32).max(2.0);
        let active_segs = ((level.clamp(0.0, 1.0)) * segs as f32).round() as usize;

        for i in 0..segs {
            let x = rect.left() + i as f32 * (seg_w + gap);
            let seg_rect =
                Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(seg_w, rect.height()));
            let ratio = i as f32 / segs as f32;
            let color = if i >= active_segs {
                theme.bg_element
            } else if ratio > 0.85 {
                theme.danger
            } else if ratio > 0.65 {
                theme.warning
            } else {
                theme.status_online
            };
            painter.rect_filled(seg_rect, CornerRadius::same(2), color);
        }
    }

    resp
}

pub(crate) use crate::voxy_ui::data::types::TransferState;

pub(crate) enum TransferAction {
    Cancel,
    Retry,
    Open,
}

pub(crate) fn voxy_file_transfer_card(
    ui: &mut Ui,
    file_name: &str,
    size_label: &str,
    progress: f32,
    state: TransferState,
) -> Option<TransferAction> {
    let theme = VoxyTheme::current(ui);
    let mut action = None;

    Frame::new()
        .fill(theme.bg_card)
        .stroke(Stroke::new(
            1.0,
            if state == TransferState::Failed {
                theme.danger
            } else {
                theme.border_subtle
            },
        ))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                ui.painter()
                    .rect_filled(icon_rect, CornerRadius::same(6), theme.bg_element);
                paint_icon(
                    ui.painter(),
                    icon_rect.shrink(8.0),
                    VoxyIcon::File,
                    theme.text_primary,
                );

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(file_name)
                                .strong()
                                .size(13.0)
                                .color(theme.text_highlight),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            match state {
                                TransferState::InProgress => {
                                    if ui.add(VoxyButton::new("✕").ghost().small()).clicked() {
                                        action = Some(TransferAction::Cancel);
                                    }
                                }
                                TransferState::Failed => {
                                    if ui.add(VoxyButton::new("Retry").small()).clicked() {
                                        action = Some(TransferAction::Retry);
                                    }
                                }
                                TransferState::Completed => {
                                    if ui.add(VoxyButton::new("Открыть").small()).clicked() {
                                        action = Some(TransferAction::Open);
                                    }
                                }
                            }
                        });
                    });

                    ui.label(egui::RichText::new(size_label).size(11.0).color(
                        if state == TransferState::Failed {
                            theme.danger
                        } else {
                            theme.text_muted
                        },
                    ));

                    if state != TransferState::Completed {
                        ui.add_space(4.0);
                        let (bar_rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 5.0),
                            Sense::hover(),
                        );
                        let p = ui.painter();
                        p.rect_filled(bar_rect, CornerRadius::same(3), theme.bg_element);
                        let fill_w = bar_rect.width() * progress.clamp(0.0, 1.0);
                        if fill_w > 0.0 {
                            let fill_rect = Rect::from_min_size(
                                bar_rect.min,
                                Vec2::new(fill_w, bar_rect.height()),
                            );
                            let bar_col = if state == TransferState::Failed {
                                theme.danger
                            } else {
                                theme.accent
                            };
                            p.rect_filled(fill_rect, CornerRadius::same(3), bar_col);
                        }
                    }
                });
            });
        });

    action
}
