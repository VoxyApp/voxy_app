use crate::str::StackStr;
use lib_utils::alloc::tracker::{self, AllocSnapshot, ScopeStat};
use lib_utils::time::Instant;
use std::fmt::Write;

pub const TOP_SCOPES: usize = 15;

pub const FRAME_BUDGET_MS: f64 = 13.3;
pub const FRAME_WINDOW: usize = 300;
const STATS_EVERY: usize = 30;

#[derive(Debug, Clone, Copy, Default)]
pub struct FrameTimeStats {
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
    pub over_budget: u32,
    pub count: u32,
}

#[derive(Debug)]
pub struct FrameTimeDebug {
    frame_times: [f64; FRAME_WINDOW],
    frame_time_idx: usize,
    frame_time_count: u32,
    over_budget: u32,
    copy_sorted: [f64; FRAME_WINDOW],
    points: [egui::Pos2; FRAME_WINDOW],
    stats: FrameTimeStats,
    stats_calc_idx: usize,
    paused: bool,
    graph_visible: bool,
}

impl Default for FrameTimeDebug {
    fn default() -> Self {
        Self {
            frame_times: [0.0; FRAME_WINDOW],
            frame_time_idx: 0,
            frame_time_count: 0,
            over_budget: 0,
            copy_sorted: [0.0; FRAME_WINDOW],
            points: [egui::Pos2::ZERO; FRAME_WINDOW],
            stats: FrameTimeStats::default(),
            stats_calc_idx: usize::MAX,
            paused: false,
            graph_visible: true,
        }
    }
}

impl FrameTimeDebug {
    #[inline]
    pub fn push_frame_time(&mut self, ms: f64) {
        if self.paused {
            return;
        }
        let i = self.frame_time_idx % FRAME_WINDOW;
        self.frame_times[i] = ms;
        self.frame_time_idx += 1;
        if self.frame_time_count < FRAME_WINDOW as u32 {
            self.frame_time_count += 1;
        }
    }

    pub fn stats(&mut self) -> FrameTimeStats {
        let n = self.frame_time_count.min(FRAME_WINDOW as u32);
        if n == 0 {
            return self.stats;
        }
        let idx = self.frame_time_idx;
        if self.stats_calc_idx != usize::MAX && idx.wrapping_sub(self.stats_calc_idx) < STATS_EVERY
        {
            return self.stats;
        }
        self.stats_calc_idx = idx;

        let filled = self.frame_time_idx.min(FRAME_WINDOW);
        let mut n = 0usize;
        let mut over = 0u32;
        for i in 0..filled {
            let v = self.frame_times[i];
            if v > 0.0 {
                self.copy_sorted[n] = v;
                if v > FRAME_BUDGET_MS {
                    over = over.saturating_add(1);
                }
                n += 1;
            }
        }
        self.over_budget = over;
        if n == 0 {
            return self.stats;
        }

        let slice = &mut self.copy_sorted[..n];
        slice.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Less));
        let len = slice.len();
        let max = slice[len - 1];

        self.stats = FrameTimeStats {
            p50: slice[len / 2],
            p95: slice[(len * 95 / 100).min(len - 1)],
            p99: slice[(len * 99 / 100).min(len - 1)],
            max,
            over_budget: self.over_budget,
            count: self.frame_time_count.min(FRAME_WINDOW as u32),
        };
        self.stats
    }

    pub fn last_frame_ms(&self) -> f64 {
        if self.frame_time_count == 0 {
            return 0.0;
        }
        let i = (self.frame_time_idx + FRAME_WINDOW - 1) % FRAME_WINDOW;
        self.frame_times[i]
    }

    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }
    pub fn graph_visible(&self) -> bool {
        self.graph_visible
    }
    pub fn set_graph_visible(&mut self, visible: bool) {
        self.graph_visible = visible;
    }

    pub fn paint_graph(&mut self, ui: &mut egui::Ui) {
        const GRAPH_W: f32 = 460.0;
        const GRAPH_HEIGHT: f32 = 70.0;
        const GRAPH_MAX_MS: f64 = 50.0;

        let n = self.frame_time_count.min(FRAME_WINDOW as u32) as usize;
        if n < 2 {
            return;
        }

        let (rect, _response) =
            ui.allocate_exact_size(egui::vec2(GRAPH_W, GRAPH_HEIGHT), egui::Sense::hover());

        if !ui.is_rect_visible(rect) {
            return;
        }

        let painter = ui.painter_at(rect);
        let y_scale = if GRAPH_MAX_MS > 0.0 {
            GRAPH_HEIGHT as f64 / GRAPH_MAX_MS
        } else {
            1.0
        };
        let step_x = GRAPH_W / (FRAME_WINDOW.saturating_sub(1)) as f32;

        let grid = [
            (13.3, egui::Color32::from_rgb(0x4c, 0xb9, 0x2a)),
            (16.6, egui::Color32::from_rgb(0xf5, 0xa6, 0x23)),
            (33.3, egui::Color32::from_rgb(0xcf, 0x5c, 0x5c)),
        ];
        for (ms, color) in grid {
            let y = rect.bottom() - (ms * y_scale) as f32;
            if y >= rect.top() - 1.0 && y <= rect.bottom() + 1.0 {
                painter.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    egui::Stroke::new(1.0, color),
                );
            }
        }

        let offset = self.frame_time_idx % FRAME_WINDOW;
        for i in 0..FRAME_WINDOW {
            let ring_i = (offset + i) % FRAME_WINDOW;
            let v = self.frame_times[ring_i];
            let x = rect.left() + (i as f32 * step_x);
            let y = rect.bottom() - (v * y_scale) as f32;
            self.points[i] = egui::pos2(x, y.clamp(rect.top(), rect.bottom()));
        }
        for i in 0..FRAME_WINDOW.saturating_sub(1) {
            painter.line_segment(
                [self.points[i], self.points[i + 1]],
                egui::Stroke::new(1.5, egui::Color32::from_rgb(0x9f, 0xe0, 0xff)),
            );
        }
    }
}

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
    show_graph: bool,
    show_alloc_stats: bool,
    pub frame_time: FrameTimeDebug,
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
            show_graph: true,
            show_alloc_stats: true,
            frame_time: FrameTimeDebug::default(),
        }
    }
}

impl AllocHudState {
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
    pub fn visible(&self) -> bool {
        self.visible
    }
    pub fn last_frame_ms(&self) -> f64 {
        self.last_frame_ms
    }
    pub fn last_frame_allocs(&self) -> u64 {
        self.last_frame_allocs
    }
    pub fn last_frame_bytes(&self) -> u64 {
        self.last_frame_bytes
    }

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

        self.frame_time.push_frame_time(self.last_frame_ms);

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

        let stats = self.frame_time.stats();
        let color = if self.last_frame_allocs == 0 {
            hud_color(0x4c, 0xb9, 0x2a)
        } else if self.last_frame_allocs < 20 {
            hud_color(0xf5, 0xa6, 0x23)
        } else {
            hud_color(0xcf, 0x5c, 0x5c)
        };

        let sense = egui::Sense::click();

        egui::Area::new(egui::Id::new("debug_alloc_hud"))
            .order(egui::Order::Debug)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-8.0, -8.0))
            .show(ctx, |ui| {
                // Жестко фиксируем ширину, чтобы правый край не дергался
                ui.set_width(500.0);

                egui::Frame::new()
                    .fill(egui::Color32::from_black_alpha(215))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        // === КНОПКИ ===
                        ui.horizontal_top(|ui| {
                            if ui.add(egui::Button::new(if self.expanded { "▾" } else { "▸" }).sense(sense)).clicked() {
                                self.expanded = !self.expanded;
                            }
                            let pause_hit = ui.add(egui::Button::new(if self.frame_time.paused() { "▶" } else { "⏸" }).sense(sense)).clicked()
                                || (ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::P)));
                            if pause_hit {
                                self.frame_time.set_paused(!self.frame_time.paused());
                            }
                            if ui.add(egui::Button::new("📋").sense(sense)).clicked() {
                                let mut text = StackStr::<1024>::new();
                                let _ = write!(
                                    text,
                                    "{:.0} FPS ({:.1}ms) | p50 {:.1} p95 {:.1} p99 {:.1} max {:.1} | {:.0}/s ({:.1}KB/s) | frame: {} ({}B, peak {})",
                                    self.fps, self.last_frame_ms,
                                    stats.p50, stats.p95, stats.p99, stats.max,
                                    self.allocs_per_sec, self.kb_per_sec,
                                    self.last_frame_allocs, self.last_frame_bytes, self.peak_frame_allocs,
                                );
                                ctx.copy_text(text.as_str().to_owned());
                            }
                            if ui.add(egui::Button::new(if self.frame_time.graph_visible() { "📉" } else { "📊" }).sense(sense)).clicked() {
                                self.frame_time.set_graph_visible(!self.frame_time.graph_visible());
                            }
                        });

                        // === СТАТИСТИКА (фиксированная ширина полей) ===
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "{:>3.0} FPS ({:>4.1}ms) | {:>5.0}/s ({:>6.1}KB/s) | frame: {:>5} ({:>5}B, peak {:>5})",
                                        self.fps,
                                        self.last_frame_ms,
                                        self.allocs_per_sec,
                                        self.kb_per_sec,
                                        self.last_frame_allocs,
                                        self.last_frame_bytes,
                                        self.peak_frame_allocs,
                                    )).monospace().size(10.5).color(color)
                                ).wrap()
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "p50: {:>4.1} p95: {:>4.1} p99: {:>4.1} max: {:>4.1} | over13.3: {:>3}/{:>3}",
                                        stats.p50,
                                        stats.p95,
                                        stats.p99,
                                        stats.max,
                                        stats.over_budget,
                                        stats.count,
                                    )).monospace().size(10.5).color(color)
                                ).wrap()
                            );
                        });

                        ui.add_space(2.0);

                        // === ВСЕГДА 15 СЛОТОВ (фиксированная ширина колонок) ===
                        for i in 0..TOP_SCOPES {
                            let s = if i < self.top_len {
                                &self.top_scopes[i]
                            } else {
                                &ScopeStat { name: "", count: 0, bytes: 0 }
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "{:<20} {:>5} ({:>5}B)", s.name, s.count, s.bytes
                                    )).monospace().size(10.0).color(color)
                                ).truncate()
                            );
                        }

                        ui.add_space(4.0);

                        // === ГРАФИК ===
                        if self.show_graph && self.frame_time.graph_visible() {
                            self.frame_time.paint_graph(ui);
                        }
                    });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_frames_stats_is_default() {
        let mut ft = FrameTimeDebug::default();
        let s = ft.stats();
        assert_eq!(
            (s.p50, s.p95, s.p99, s.max, s.over_budget, s.count),
            (0.0, 0.0, 0.0, 0.0, 0, 0)
        );
    }

    #[test]
    fn percentiles_and_max_and_over_budget() {
        let mut ft = FrameTimeDebug::default();
        for i in 0..200 {
            ft.push_frame_time(if i % 2 == 0 { 1.0 } else { 20.0 });
        }
        let s = ft.stats();
        assert_eq!(s.count, 200);
        assert_eq!(s.max, 20.0);
        assert_eq!(s.over_budget, 100);
        assert_eq!(s.p50, 20.0);
        assert_eq!(s.p95, 20.0);
        assert_eq!(s.p99, 20.0);
    }

    #[test]
    fn ring_wraps_without_overflow_and_dead_slots_ignored() {
        let mut ft = FrameTimeDebug::default();
        for i in 0..FRAME_WINDOW + 50 {
            ft.push_frame_time(if i % 2 == 0 { 1.0 } else { 20.0 });
        }
        let s = ft.stats();
        assert_eq!(s.count, FRAME_WINDOW as u32);
        assert!(s.p99 >= s.p50);
        assert!(s.max >= s.p99);
    }

    #[test]
    fn pause_stops_recording_but_keeps_stats() {
        let mut ft = FrameTimeDebug::default();
        for _ in 0..10 {
            ft.push_frame_time(5.0);
        }
        let before = ft.stats();
        ft.set_paused(true);
        for _ in 0..50 {
            ft.push_frame_time(100.0);
        }
        let after = ft.stats();
        assert_eq!(before.max, after.max);
        assert_eq!(after.max, 5.0);
        assert!(after.count >= before.count);
        let mut ft2 = FrameTimeDebug::default();
        ft2.set_paused(true);
        ft2.push_frame_time(100.0);
        assert_eq!(ft2.stats().count, 0);
        ft2.set_paused(false);
        assert!(!ft2.paused());
        ft2.push_frame_time(7.0);
        assert_eq!(ft2.stats().count, 1);
    }

    #[test]
    fn last_frame_ms_tracks_most_recent() {
        let mut ft = FrameTimeDebug::default();
        ft.push_frame_time(7.0);
        ft.push_frame_time(9.0);
        assert_eq!(ft.last_frame_ms(), 9.0);
    }

    #[test]
    fn stats_cached_between_recalc_windows() {
        let mut ft = FrameTimeDebug::default();
        for _ in 0..10 {
            ft.push_frame_time(3.0);
        }
        let first = ft.stats();
        for _ in 0..5 {
            ft.push_frame_time(100.0);
        }
        let second = ft.stats();
        assert_eq!(first.max, second.max);
        assert_eq!(first.count, second.count);
    }
}
