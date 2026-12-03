use crate::voxy_ui::app::bench::{BenchReport, scenario};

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
