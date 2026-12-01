//! Headless allocation-counting test for the Voxy app frame loop.
//!
//! Runs real `VoxyApp` frames through `egui::Context::run_ui` and measures
//! allocations via the `CountingAllocator::thread_snapshot()` — the same
//! mechanism the HUD uses.  Prints a per-screen report after the run.
//!
//! Run with:
//!   cargo test --lib headless_screens_alloc_report -- --nocapture

#[cfg(test)]
mod alloc_bench {
    use super::*;
    use crate::alloc::tracker::{self, ScopeStat};
    use crate::voxy_ui::app::{BENCH_SCENARIO_COUNT, VoxyApp, apply_bench_scenario, bench_scenario_label};
    use crate::voxy_ui::{AppScreen, Component, ComponentKind, DockTree};
    use lib_utils::time::Instant;

    struct ScreenReport {
        label: &'static str,
        fps: f64,
        avg_ms: f64,
        allocs_per_sec: f64,
        kb_per_sec: f64,
        avg_frame_allocs: u64,
        avg_frame_bytes: u64,
        peak_frame_allocs: u64,
        top_scopes: [ScopeStat; 3],
        top_len: usize,
    }

    fn run_frames(
        app: &mut VoxyApp,
        ctx: &egui::Context,
        raw_input: &egui::RawInput,
        count: usize,
        time_sec: &mut f64,
    ) {
        for _ in 0..count {
            *time_sec += 1.0 / 75.0;
            let mut input = raw_input.clone();
            input.time = Some(*time_sec);

            let mut output = ctx.run_ui(input, |ui| {
                app.tick_logic(ui.ctx());
                app.draw_ui(ui);
            });
            output.textures_delta.clear();
        }
    }

    fn measure_scenario(
        label: &'static str,
        app: &mut VoxyApp,
        ctx: &egui::Context,
        raw_input: &egui::RawInput,
        time_sec: &mut f64,
    ) -> ScreenReport {
        // 1. Прогрев (5 кадров, чтобы стабилизировались окна и кеши)
        run_frames(app, ctx, raw_input, 5, time_sec);

        // 2. Замер 20 стабильных кадров
        const FRAMES: usize = 20;
        let mut total_allocs = 0u64;
        let mut total_bytes = 0u64;
        let mut peak_allocs = 0u64;
        let mut total_secs = 0.0f64;
        let mut last_top = [ScopeStat {
            name: "",
            count: 0,
            bytes: 0,
        }; 3];
        let mut last_top_len = 0;

        for _ in 0..FRAMES {
            let mut dummy = [ScopeStat {
                name: "",
                count: 0,
                bytes: 0,
            }; 1];
            let _ = tracker::take_frame_top_scopes(&mut dummy);

            *time_sec += 1.0 / 75.0;
            let mut input = raw_input.clone();
            input.time = Some(*time_sec);

            let t0 = Instant::now();
            let before = tracker::thread_snapshot();

            let mut output = ctx.run_ui(input, |ui| {
                app.tick_logic(ui.ctx());
                app.draw_ui(ui);
            });
            output.textures_delta.clear();

            let after = tracker::thread_snapshot();
            let elapsed = t0.elapsed().as_secs_f64();

            let f_allocs = after.count.saturating_sub(before.count);
            let f_bytes = after.bytes.saturating_sub(before.bytes);

            total_allocs += f_allocs;
            total_bytes += f_bytes;
            peak_allocs = peak_allocs.max(f_allocs);
            total_secs += elapsed;
            last_top_len = tracker::take_frame_top_scopes(&mut last_top);
        }

        let avg_frame_allocs = total_allocs / FRAMES as u64;
        let avg_frame_bytes = total_bytes / FRAMES as u64;
        let avg_ms = (total_secs / FRAMES as f64) * 1000.0;
        // Ограничиваем отображаемый FPS 75 как в v-sync HUD, либо считаем реальный 1000 / avg_ms
        let fps = (1000.0 / avg_ms.max(0.001)).min(75.0);
        let allocs_per_sec = avg_frame_allocs as f64 * fps;
        let kb_per_sec = (avg_frame_bytes as f64 / 1024.0) * fps;

        ScreenReport {
            label,
            fps,
            avg_ms,
            allocs_per_sec,
            kb_per_sec,
            avg_frame_allocs,
            avg_frame_bytes,
            peak_frame_allocs: peak_allocs,
            top_scopes: last_top,
            top_len: last_top_len,
        }
    }

    #[tokio::test]
    async fn headless_screens_alloc_report() {
        let ctx = egui::Context::default();
        let mut raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            ..Default::default()
        };
        let mut time_sec = 1.0;
        raw_input.time = Some(time_sec);

        let mut app = VoxyApp::new_with_ctx(&ctx, "127.0.0.1:0".to_string());
        // Отключаем сам HUD на время бенчмарка, чтобы не мешал замерам
        #[cfg(debug_assertions)]
        {
            app.alloc_hud.set_visible(false);
        }

        let mut reports = Vec::new();

        for idx in 0..BENCH_SCENARIO_COUNT {
            apply_bench_scenario(&mut app, idx);
            reports.push(measure_scenario(
                bench_scenario_label(idx),
                &mut app,
                &ctx,
                &raw_input,
                &mut time_sec,
            ));
        }

        println!("\n=== HEADLESS ALLOCATION REPORT ===");
        for r in &reports {
            println!(
                "{}: {:.0} FPS ({:.1}ms) | {:.0}/s ({:.1}KB/s) | frame: {} ({}B, peak {})",
                r.label,
                r.fps,
                r.avg_ms,
                r.allocs_per_sec,
                r.kb_per_sec,
                r.avg_frame_allocs,
                r.avg_frame_bytes,
                r.peak_frame_allocs,
            );
            for i in 0..r.top_len {
                let s = r.top_scopes[i];
                println!("    • {} — {} ({}B)", s.name, s.count, s.bytes);
            }
        }
        println!("==================================\n");
    }
}
