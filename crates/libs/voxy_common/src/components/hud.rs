use crate::alloc::tracker::{self, AllocSnapshot, ScopeStat};
use crate::str::StackStr;
use lib_utils::time::Instant;
use std::fmt::Write;

pub const TOP_SCOPES: usize = 15;

/// Simple RGBA colors for the HUD, independent of voxy_ui::theme to avoid
/// a module cycle (alloc ↔ voxy_ui).
fn hud_color(green: u8, red: u8, amber: u8) -> egui::Color32 {
    egui::Color32::from_rgb(green, red, amber)
}

pub struct AllocHudState {
    frame_start: AllocSnapshot,
    frame_start_instant: Instant,
    last_frame_ms: f64,
    last_frame_allocs: u64,
    last_frame_bytes: u64,
    peak_frame_allocs: u64,
    window_start_time: f64,
    window_allocs: u64,
    window_bytes: u64,
    window_frames: u32,
    fps: f64,
    allocs_per_sec: f64,
    kb_per_sec: f64,
    top_scopes: [ScopeStat; TOP_SCOPES],
    top_len: usize,
    visible: bool,
    expanded: bool,
}

impl Default for AllocHudState {
    fn default() -> Self {
        Self {
            frame_start: tracker::snapshot(),
            frame_start_instant: Instant::now(),
            last_frame_ms: 0.0,
            last_frame_allocs: 0,
            last_frame_bytes: 0,
            peak_frame_allocs: 0,
            window_start_time: 0.0,
            window_allocs: 0,
            window_bytes: 0,
            window_frames: 0,
            fps: 0.0,
            allocs_per_sec: 0.0,
            kb_per_sec: 0.0,
            top_scopes: [ScopeStat {
                name: "",
                count: 0,
                bytes: 0,
            }; TOP_SCOPES],
            top_len: 0,
            visible: true,
            expanded: true,
        }
    }
}

impl AllocHudState {
    /// Вызывать первой строкой `eframe::App::logic`.
    #[inline]
    pub fn begin_frame(&mut self, now_secs: f64) {
        let mut dummy = [ScopeStat {
            name: "",
            count: 0,
            bytes: 0,
        }; 1];
        let _ = tracker::take_frame_top_scopes(&mut dummy);

        self.frame_start = tracker::snapshot();
        self.frame_start_instant = Instant::now();
        if self.window_start_time == 0.0 {
            self.window_start_time = now_secs;
        }
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    /// Вызывать последней строкой `eframe::App::ui` (перед `return` в auth и в конце метода).
    pub fn end_frame_and_draw(&mut self, ctx: &egui::Context, now_secs: f64) {
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::A)) {
            self.visible = !self.visible;
        }

        let end = tracker::snapshot();
        self.last_frame_ms = self.frame_start_instant.elapsed().as_secs_f64() * 1000.0;
        self.last_frame_allocs = end.count.saturating_sub(self.frame_start.count);
        self.last_frame_bytes = end.bytes.saturating_sub(self.frame_start.bytes);
        self.peak_frame_allocs = self.peak_frame_allocs.max(self.last_frame_allocs);
        self.top_len = tracker::take_frame_top_scopes(&mut self.top_scopes);

        self.window_frames += 1;
        self.window_allocs += self.last_frame_allocs;
        self.window_bytes += self.last_frame_bytes;

        let dt = now_secs - self.window_start_time;
        if dt >= 0.5 {
            self.fps = self.window_frames as f64 / dt;
            self.allocs_per_sec = self.window_allocs as f64 / dt;
            self.kb_per_sec = (self.window_bytes as f64 / 1024.0) / dt;
            self.window_frames = 0;
            self.window_allocs = 0;
            self.window_bytes = 0;
            self.window_start_time = now_secs;
        }

        if !self.visible {
            return;
        }

        let mut text = StackStr::<384>::new();
        let _ = write!(
            text,
            "{:.0} FPS ({:.1}ms) | {:.0}/s ({:.1}KB/s) | frame: {} ({}B, peak {})",
            self.fps,
            self.last_frame_ms,
            self.allocs_per_sec,
            self.kb_per_sec,
            self.last_frame_allocs,
            self.last_frame_bytes,
            self.peak_frame_allocs,
        );

        if self.expanded && self.top_len > 0 {
            for i in 0..self.top_len {
                let s = self.top_scopes[i];
                let _ = write!(text, "\n  {} — {} ({}B)", s.name, s.count, s.bytes);
            }
        }

        let color = if self.last_frame_allocs == 0 {
            hud_color(0x4c, 0xb9, 0x2a) // green
        } else if self.last_frame_allocs < 20 {
            hud_color(0xf5, 0xa6, 0x23) // amber
        } else {
            hud_color(0xcf, 0x5c, 0x5c) // red
        };

        egui::Area::new(egui::Id::new("debug_alloc_hud"))
            .order(egui::Order::Debug)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-8.0, -8.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_black_alpha(215))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(text.as_str())
                                        .monospace()
                                        .size(11.0)
                                        .color(color),
                                )
                                .selectable(true),
                            );
                            if ui
                                .small_button(if self.expanded { "▾" } else { "▸" })
                                .clicked()
                            {
                                self.expanded = !self.expanded;
                            }
                            if ui.small_button("📋").clicked() {
                                ctx.copy_text(text.as_str().to_owned());
                            }
                        });
                    });
            });
    }
}
