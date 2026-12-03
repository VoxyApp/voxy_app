use voxy_dock::{ComponentRef, Layout};

use crate::voxy_ui::{AppScreen, VoxyApp, app::registry};

pub struct BenchReport {
    pub label: &'static str,
    pub fps: f64,
    pub avg_ms: f64,
    pub allocs_per_sec: f64,
    pub kb_per_sec: f64,
    pub avg_frame_allocs: u64,
    pub avg_frame_bytes: u64,
    pub peak_frame_allocs: u64,
    pub top_scopes: [voxy_common::alloc::tracker::ScopeStat; 3],
    pub top_len: usize,
}
