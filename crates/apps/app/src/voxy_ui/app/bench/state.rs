use crate::voxy_ui::app::VoxyApp;
use crate::voxy_ui::app::bench::{BenchReport, scenario};
use crate::voxy_ui::app::registry;
use crate::voxy_ui::screens::chat_screen::ChatsScreenState;
use egui::Vec2;
use voxy_dock::{ComponentRef, Layout};

pub struct BenchAllocState {
    pub idx: usize,
    pub frames_on_scenario: usize,
    pub active: bool,
    pub frame_allocs: Vec<u64>,
    pub frame_bytes: Vec<u64>,
    pub last_top: [voxy_common::alloc::tracker::ScopeStat; 3],
    pub last_top_len: usize,
    pub before: Option<voxy_common::alloc::tracker::AllocSnapshot>,
    pub manual_advance: bool,
}

impl Default for BenchAllocState {
    fn default() -> Self {
        Self {
            idx: 0,
            frames_on_scenario: 0,
            active: false,
            frame_allocs: Vec::with_capacity(256),
            frame_bytes: Vec::with_capacity(256),
            last_top: [voxy_common::alloc::tracker::ScopeStat {
                name: "",
                count: 0,
                bytes: 0,
            }; 3],
            last_top_len: 0,
            before: None,
            manual_advance: false,
        }
    }
}

impl BenchAllocState {
    pub fn begin_frame(&mut self) {
        if !self.active {
            return;
        }
        self.before = Some(voxy_common::alloc::tracker::thread_snapshot());
        let mut dummy = [voxy_common::alloc::tracker::ScopeStat {
            name: "",
            count: 0,
            bytes: 0,
        }; 1];
        let _ = voxy_common::alloc::tracker::take_frame_top_scopes(&mut dummy);
    }

    pub fn end_frame(&mut self) -> bool {
        if !self.active {
            return false;
        }
        let after = voxy_common::alloc::tracker::thread_snapshot();
        if let Some(before) = self.before.take() {
            if self.frames_on_scenario >= 5 {
                self.frame_allocs
                    .push(after.count.saturating_sub(before.count));
                self.frame_bytes
                    .push(after.bytes.saturating_sub(before.bytes));
            }
        }
        let mut top = [voxy_common::alloc::tracker::ScopeStat {
            name: "",
            count: 0,
            bytes: 0,
        }; 3];
        self.last_top_len = voxy_common::alloc::tracker::take_frame_top_scopes(&mut top);
        self.last_top = top;

        const FRAMES_PER_SCENARIO: usize = 225;
        self.frames_on_scenario += 1;
        if self.frames_on_scenario >= FRAMES_PER_SCENARIO {
            self.manual_advance = true;
            return true;
        }
        false
    }

    pub(crate) fn advance_scenario(&mut self) {
        self.idx = (self.idx + 1) % super::scenario::BENCH_SCENARIO_COUNT;
        self.frames_on_scenario = 0;
        self.frame_allocs.clear();
        self.frame_bytes.clear();
    }

    pub fn current_label(&self) -> &'static str {
        scenario::label(self.idx)
    }

    pub fn bench_report(&self) -> Option<BenchReport> {
        if self.frame_allocs.is_empty() {
            return None;
        }
        let total_allocs: u64 = self.frame_allocs.iter().sum();
        let total_bytes: u64 = self.frame_bytes.iter().sum();
        let n = self.frame_allocs.len() as u64;
        let avg_frame_allocs = total_allocs / n;
        let avg_frame_bytes = total_bytes / n;
        let peak = self.frame_allocs.iter().copied().max().unwrap_or(0);
        let fps = 75.0;
        let avg_ms = 1000.0 / fps;
        let allocs_per_sec = avg_frame_allocs as f64 * fps;
        let kb_per_sec = (avg_frame_bytes as f64 / 1024.0) * fps;
        Some(BenchReport {
            label: self.current_label(),
            fps,
            avg_ms,
            allocs_per_sec,
            kb_per_sec,
            avg_frame_allocs,
            avg_frame_bytes,
            peak_frame_allocs: peak,
            top_scopes: self.last_top,
            top_len: self.last_top_len,
        })
    }
}

/// Сборщик статистики «до/после» (план §3+§4). Два режима, гоняются из `VoxyApp::tick_logic`
/// каждый кадр (всё снимается динамически, руками ничего не меряем):
///  - `Static` — каждый экран сценария (`scenario::apply`) держится 5-10 сек, собираются времена кадров;
///  - `Dynamic` — программная прокрутка ленты 1/2/3 панелей одновременно 600 msg/сек, времена кадров.
/// Отчёт (avg/p50/p95/p99/max + аллокации когда включено alloc-profiling) выводится в консоль по завершении режима.
/// Живёт под `alloc-profiling` вместе с HUD (время кадра — отладочная метрика).
#[cfg(feature = "alloc-profiling")]
pub struct BenchStats {
    pub mode: BenchMode,
    /// Индекс сценария для статичного режима (0..BENCH_SCENARIO_COUNT).
    pub scenario_idx: usize,
    /// Кадров в текущем режиме (5 сек для статики, 10 для динамики).
    frames_budget: u32,
    frames_left: u32,
    active: bool,
    /// dt-сумма шага скролла 600 msg/сек независимо от реального FPS.
    scroll_accum: f64,
    frame_times: Vec<f64>,
    frame_allocs: Vec<u64>,
    frame_bytes: Vec<u64>,
}

#[cfg(feature = "alloc-profiling")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BenchMode {
    /// Держать каждый экран сценария статично (N кадров), снять времена кадров.
    Static,
    /// Прокрутка ленты 1/2/3 панелей одновременно.
    Dynamic { panes: u8 },
}

#[cfg(feature = "alloc-profiling")]
impl Default for BenchStats {
    fn default() -> Self {
        Self {
            mode: BenchMode::Static,
            scenario_idx: 0,
            frames_budget: 300,
            frames_left: 300,
            active: false,
            scroll_accum: 0.0,
            frame_times: Vec::with_capacity(700),
            frame_allocs: Vec::with_capacity(700),
            frame_bytes: Vec::with_capacity(700),
        }
    }
}

#[cfg(feature = "alloc-profiling")]
impl BenchStats {
    /// Начать прогон: статичный режим → сценарий 0; динамический → `panes` панелей, скролл.
    /// Возвращает число кадров бюджета.
    pub fn start(&mut self, mode: BenchMode, app: &mut VoxyApp) -> u32 {
        self.mode = mode;
        self.scenario_idx = 0;
        self.frame_times.clear();
        self.frame_allocs.clear();
        self.frame_bytes.clear();
        self.scroll_accum = 0.0;
        match mode {
            BenchMode::Static => {
                self.frames_budget = 300; // 5 сек @ 60fps — каждый экран
                scenario::apply(app, self.scenario_idx);
            }
            BenchMode::Dynamic { panes } => {
                self.frames_budget = 600; // 10 сек @ 60fps
                self.panes_seed(app, panes);
            }
        }
        self.frames_left = self.frames_budget;
        self.active = true;
        self.frames_budget
    }

    /// Установить индекс сценария статики (вызывается до `start(BenchMode::Static)`).
    pub fn set_scenario(&mut self, idx: usize) {
        self.scenario_idx = idx;
    }

    /// Текущий режим в строку для лога.
    pub fn mode_label(&self) -> &'static str {
        match self.mode {
            BenchMode::Static => "static",
            BenchMode::Dynamic { panes } => match panes {
                1 => "dynamic-1pane",
                2 => "dynamic-2panes",
                3 => "dynamic-3panes",
                _ => "dynamic",
            },
        }
    }

    /// Открыть 1/2/3 чата (сценарии 4/5/7) для динамической прокрутки.
    fn panes_seed(&mut self, app: &mut VoxyApp, panes: u8) {
        let chat1 = app.state.data.chats().chats.first().map(|c| c.id).unwrap_or(1);
        let chat2 = app.state.data.chats().chats.get(1).map(|c| c.id).unwrap_or(2);
        app.state.data.set_logged_in(true);
        app.state.data.select_chat(chat1);
        app.state.chats.main_chats_selected_id = Some(chat1);
        app.state.chats.chat_slot_seen = None;
        app.state.chats.selected_chat_id = Some(chat1);
        let layout = match panes {
            1 => voxy_dock::Layout::leaf(voxy_dock::ComponentRef::new(registry::COMP_CHATS, 0)),
            2 => voxy_dock::Layout::hsplit(
                &[0.5],
                vec![
                    voxy_dock::Layout::leaf(voxy_dock::ComponentRef::new(registry::COMP_CHATS, 0)),
                    voxy_dock::Layout::leaf(voxy_dock::ComponentRef::new(registry::COMP_THREAD, chat2)),
                ],
            ),
            3 => voxy_dock::Layout::hsplit(
                &[0.5],
                vec![
                    voxy_dock::Layout::leaf(voxy_dock::ComponentRef::new(registry::COMP_CHATS, 0)),
                    voxy_dock::Layout::vsplit(
                        &[0.5],
                        vec![
                            voxy_dock::Layout::leaf(voxy_dock::ComponentRef::new(registry::COMP_THREAD, chat1)),
                            voxy_dock::Layout::leaf(voxy_dock::ComponentRef::new(registry::COMP_THREAD, chat2)),
                        ],
                    ),
                ],
            ),
            _ => voxy_dock::Layout::leaf(voxy_dock::ComponentRef::new(registry::COMP_CHATS, 0)),
        };
        app.dock.apply_layout(&layout);
    }

    /// Инжектить программный скролл ползунка в каждую из `panes` лент чата (план §4.1, «листаются
    /// N чатов разом»): реальный `vertical_scroll_offset` каждой ленты, НЕ глобальный smooth_scroll_delta.
    /// Заполняет `chats.bench_scroll_offsets` одним значением на ленту; каждый кадр offset растёт.
    /// Принимает `&mut ChatsScreenState` (не весь VoxyApp), чтобы не конфликтовать с заимствованием
    /// `self` из bench-поля в tick_logic.
    pub fn apply_feeds_scroll(&mut self, chats: &mut ChatsScreenState, dt: f64) {
        if !self.active {
            return;
        }
        let BenchMode::Dynamic { panes } = self.mode else {
            return;
        };
        const PX_PER_FRAME: f64 = 480.0; // 600 msg/сек × 48px ÷ 60fps
        self.scroll_accum += dt * (PX_PER_FRAME * 60.0); // dt-нормировано, ~480/кадр @60fps
        let step = self.scroll_accum;
        let mut offsets = Vec::with_capacity(panes as usize);
        for _ in 0..panes {
            offsets.push(step as f32);
        }
        chats.bench_scroll_offsets = offsets;
        self.scroll_accum = 0.0;
    }

    /// Снять метрики кадра динамически (каждый кадр из `tick_logic`). Возвращает true когда режим завершён.
    /// `alloc_now`/`bytes_now` — дельта аллокаций с начала кадра (трекер), 0 если alloc-profiling off в HUD.
    pub fn record_frame(&mut self, frame_ms: f64, alloc_now: u64, bytes_now: u64) -> bool {
        if !self.active {
            return false;
        }
        self.frame_times.push(frame_ms);
        self.frame_allocs.push(alloc_now);
        self.frame_bytes.push(bytes_now);
        if self.frames_left == 0 {
            return true;
        }
        self.frames_left -= 1;
        self.frames_left == 0
    }

    /// Следующий сценарий статики (цикл по `BENCH_SCENARIO_COUNT`). Динамика всегда одна.
    pub fn advance(&mut self, app: &mut VoxyApp) -> Option<BenchMode> {
        match self.mode {
            BenchMode::Static => {
                self.scenario_idx += 1;
                if self.scenario_idx >= scenario::BENCH_SCENARIO_COUNT {
                    return None; // статика закончилась → можно запускать динамику
                }
                scenario::apply(app, self.scenario_idx);
                self.frames_left = self.frames_budget;
                self.frame_times.clear();
                self.frame_allocs.clear();
                self.frame_bytes.clear();
                Some(BenchMode::Static)
            }
            BenchMode::Dynamic { .. } => None,
        }
    }

    /// Отчёт в консоль (план §4.2) — avg/p50/p95/p99/max + аллокации/сек.
    pub fn finish(&mut self) -> Option<BenchStatsReport> {
        if self.frame_times.is_empty() {
            return None;
        }
        let mut sorted = Vec::with_capacity(self.frame_times.len());
        sorted.extend(self.frame_times.iter().copied());
        sorted.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Less));
        let n = sorted.len();
        let avg = sorted.iter().copied().sum::<f64>() / n as f64;
        let p50 = sorted[n / 2];
        let p95 = sorted[(n * 95 / 100).min(n.saturating_sub(1))];
        let p99 = sorted[(n * 99 / 100).min(n.saturating_sub(1))];
        let max = sorted[n - 1];
        let avg_allocs = self.frame_allocs.iter().copied().sum::<u64>() / n as u64;
        let avg_bytes = self.frame_bytes.iter().copied().sum::<u64>() / n as u64;
        let report = BenchStatsReport {
            mode: self.mode_label().to_owned(),
            scenario: self.scenario_idx,
            avg,
            p50,
            p95,
            p99,
            max,
            avg_allocs_per_frame: avg_allocs,
            avg_bytes_per_frame: avg_bytes,
            frames: n,
        };
        tracing::info!(
            target: "voxy::bench_stats",
            "bench {}#{} done: avg={:.1}ms p50={:.1} p95={:.1} p99={:.1} max={:.1} | allocs/frame={} B/frame={} frames={}",
            report.mode, report.scenario, avg, p50, p95, p99, max, avg_allocs, avg_bytes, n,
        );
        self.active = false;
        Some(report)
    }

    pub fn active(&self) -> bool {
        self.active
    }
}

#[cfg(feature = "alloc-profiling")]
#[derive(Debug, Clone)]
pub struct BenchStatsReport {
    pub mode: String,
    pub scenario: usize,
    pub avg: f64,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
    pub avg_allocs_per_frame: u64,
    pub avg_bytes_per_frame: u64,
    pub frames: usize,
}
