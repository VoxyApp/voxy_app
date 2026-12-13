//! Headless allocation-counting test for the Voxy app frame loop.
//!
//! Runs real `VoxyApp` frames through `egui::Context::run_ui` and measures
//! allocations via the `CountingAllocator::thread_snapshot()` — the same
//! mechanism the HUD uses.  Prints a per-screen report after the run.
//!
//! Run with:
//!   cargo test --lib headless_screens_alloc_report -- --nocapture

#[cfg(test)]
#[cfg(feature = "alloc-profiling")]
mod alloc_bench {
    use super::*;
    use crate::voxy_ui::{
        VoxyApp,
        bench::scenario::{self, BENCH_SCENARIO_COUNT},
    };
    use lib_utils::time::Instant;
    use voxy_common::alloc::tracker::{self, ScopeStat};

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
            scenario::apply(&mut app, idx);
            reports.push(measure_scenario(
                scenario::label(idx),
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

    /// HUD без heap-аллокаций на горячем пути: кольцо времени кадра и расчёт перцентилей — стек.
    #[test]
    fn hud_frame_time_compute_alloc_free() {
        use voxy_common::components::hud::FrameTimeDebug;

        // Прогрев TLS счётчика текущего потока.
        let warmup = tracker::thread_snapshot();
        let _ = warmup;
        let before = tracker::thread_snapshot();
        {
            let mut ft = FrameTimeDebug::default();
            // Кольцо заполняется и оборачивается — без heap.
            for i in 0..(voxy_common::components::hud::FRAME_WINDOW * 3) {
                ft.push_frame_time((i % 50) as f64);
            }
            // Раз в STATS_EVERY пересчёт перцентилей на стековом буфере, иначе кэш.
            for _ in 0..20 {
                let s = ft.stats();
                let _ = s.p50 + s.p95 + s.p99 + s.max;
                let _ = ft.last_frame_ms();
            }
        }
        let after = tracker::thread_snapshot();
        let delta_count = after.count.saturating_sub(before.count);
        let delta_bytes = after.bytes.saturating_sub(before.bytes);
        assert_eq!(
            delta_count, 0,
            "HUD maths path allocated {} heap objects ({}B) — FrameTimeDebug должен быть stack-only",
            delta_count, delta_bytes,
        );
    }

    /// Время кадра и аллокации экранов: статика (сценарий 4, чат, 300 кадров) + динамика (тот же чат +
    /// программный скролл 600 msg/сек, 600 кадров). Каждый кадр — время кадра через
    /// `alloc_hud.last_frame_ms()` (кольцо HUD) и дельта аллокаций потока.
    #[tokio::test]
    async fn bench_baseline_static_and_scroll_to_file() {
        use std::fmt::Write as _;
        fn frame_stats(
            app: &mut VoxyApp,
            ctx: &egui::Context,
            raw_input: &egui::RawInput,
            time_sec: &mut f64,
            frames: usize,
            panes: usize,
            out_times: &mut Vec<f64>,
            out_allocs: &mut Vec<u64>,
        ) {
            out_times.reserve(frames);
            out_allocs.reserve(frames);
            // 30 сообщений/сек × 48px/msg ÷ 60fps = 24 px/кадр на ЛЕНТУ — листаем с максимальной
            // скоростью как «30 сообщений/сек», ползунком каждой ленты (bench_scroll_offsets), не
            // глобальным delta. panes=0 → статика (offsets пуст, скролла нет).
            const PX_PER_FEED_PER_FRAME: f32 = 30.0 * 48.0 / 60.0;
            const WARMUP_FRAMES: usize = 6; // первые кадры сценария = прогрев (font-atlas/раскладка/кэш), в статистику не идут
            let mut skipped = 0usize;
            for f in 0..frames {
                *time_sec += 1.0 / 60.0;
                let mut input = raw_input.clone();
                input.time = Some(*time_sec);
                app.state.chats.bench_scroll_offsets = if panes == 0 {
                    Vec::new()
                } else {
                    vec![PX_PER_FEED_PER_FRAME; panes]
                };
                let before = tracker::thread_snapshot();
                let mut output = ctx.run_ui(input, |ui| {
                    app.tick_logic(ui.ctx());
                    app.draw_ui(ui);
                });
                output.textures_delta.clear();
                let after = tracker::thread_snapshot();
                if f < WARMUP_FRAMES {
                    skipped += 1;
                    continue; // прогрев — не в статистику
                }
                out_times.push(app.alloc_hud.last_frame_ms());
                out_allocs.push(after.count.saturating_sub(before.count));
                // сбрасываем верхние скоупы кадра, чтобы не копились
                let mut dummy = [tracker::ScopeStat { name: "", count: 0, bytes: 0 }; 1];
                let _ = tracker::take_frame_top_scopes(&mut dummy);
            }
            assert!(skipped == frames.min(WARMUP_FRAMES), "warmup skipped count wrong");
        }

        fn stats(v: &[f64]) -> (f64, f64, f64, f64, f64) {
            let mut s: Vec<f64> = v.to_vec();
            s.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Less));
            let n = s.len();
            let avg = s.iter().copied().sum::<f64>() / n as f64;
            let p50 = s[n / 2];
            let p95 = s[(n * 95 / 100).min(n.saturating_sub(1))];
            let p99 = s[(n * 99 / 100).min(n.saturating_sub(1))];
            let max = s[n - 1];
            (avg, p50, p95, p99, max)
        }

        let (ctx, raw_input) = {
            let cc = egui::Context::default();
            let mut ri = egui::RawInput::default();
            ri.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0)));
            ri.time = Some(0.0);
            (cc, ri)
        };
        let mut app = VoxyApp::new_with_ctx(&ctx, "127.0.0.1:0".to_string());
        app.alloc_hud.set_visible(false); // HUD цифры не рисуем — меряем сам кадр, не расход
        let mut time_sec = 0.0f64;

        const STATIC_FRAMES: usize = 300;
        const SCROLL_FRAMES: usize = 600;
        // Макс скорость скролла: 30 сообщений/сек × 48px/msg ÷ 60fps = 24 px/кадр НА ЛЕНТУ (листаем ползунком ленты),
        // панes=1/2/3 — один/два/три чата листаются ОДНОВРЕМЕННО на одной скорости.
        const SCROLL_MSG_PER_SEC: usize = 30;
        const SCENARIOS: usize = scenario::BENCH_SCENARIO_COUNT;
        // (режим скролла «N чатов листаются разом», сценарий с N лентами):
        // 1 чат→сцен4 (открытый чат); 2 чата→сцен7 (вертикальный split, 2 ленты); 3 чата→сцен8 (новый, 3 ленты).
        const SCROLL_MODES: &[(usize, usize)] = &[(1, 4), (2, 7), (3, 8)];

        let mut per_static: Vec<(f64, f64, f64, f64, f64, u64)> = Vec::with_capacity(SCENARIOS);
        // per_scroll[mode_idx] — замер конкретного «N чатов листаются разом @30msg/s» (все ленты на max скорости).
        let mut per_scroll: Vec<Vec<Option<(f64, f64, f64, f64, f64, u64)>>> = SCROLL_MODES.iter().map(|_| vec![None; SCENARIOS]).collect();
        let mut labels: Vec<&'static str> = Vec::with_capacity(SCENARIOS);
        for idx in 0..SCENARIOS {
            scenario::apply(&mut app, idx);
            let mut s_times: Vec<f64> = Vec::new();
            let mut s_allocs: Vec<u64> = Vec::new();
            frame_stats(&mut app, &ctx, &raw_input, &mut time_sec, STATIC_FRAMES, 0, &mut s_times, &mut s_allocs);
            let (sa, sp50, sp95, sp99, smax) = stats(&s_times);
            per_static.push((sa, sp50, sp95, sp99, smax, s_allocs.iter().copied().sum::<u64>() / s_allocs.len() as u64));
            labels.push(scenario::label(idx));
        }
        for (mode_idx, &(panes, scen)) in SCROLL_MODES.iter().enumerate() {
            scenario::apply(&mut app, scen);
            let mut d_times: Vec<f64> = Vec::new();
            let mut d_allocs: Vec<u64> = Vec::new();
            // panes лент листаются ОДНОВРЕМЕННО, каждая на 24px/кадр (30msg/s).
            frame_stats(&mut app, &ctx, &raw_input, &mut time_sec, SCROLL_FRAMES, panes, &mut d_times, &mut d_allocs);
            let (da, dp50, dp95, dp99, dmax) = stats(&d_times);
            per_scroll[mode_idx][scen] = Some((da, dp50, dp95, dp99, dmax, d_allocs.iter().copied().sum::<u64>() / d_allocs.len() as u64));
        }

        println!("# Frame-time and allocs per screen");

        // Таблица 1: статика (без скролла), все экраны.
        println!("## static (no scroll)");
        println!("| screen | frames | frame_ms_avg | p50 | p95 | p99 | max | allocs/f |");
        println!("|---|---|---|---|---|---|---|---|");
        for idx in 0..SCENARIOS {
            let l = labels[idx];
            let (a, p50, p95, p99, mx, al) = per_static[idx];
            println!("| {} | {STATIC_FRAMES} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {} |", l, a, p50, p95, p99, mx, al);
        }
        println!();

        // Таблица 2-4: отдельные на каждый режим скролла (сколько лент листается разом @msg/s).
        for (mode_idx, &(panes, scen)) in SCROLL_MODES.iter().enumerate() {
            let mode_name = match panes {
                1 => "scroll_1chat".to_string(),
                2 => "scroll_2chats".to_string(),
                _ => format!("scroll_{panes}chats"),
            };
            let l = labels[scen];
            println!("## {mode_name} ({panes} feeds @ {SCROLL_MSG_PER_SEC}msg/s each, simultaneous, scenario {scen})");
            println!("| screen | frames | frame_ms_avg | p50 | p95 | p99 | max | allocs/f | msg/s | feeds |");
            println!("|---|---|---|---|---|---|---|---|---|---|");
            if let Some((a, p50, p95, p99, mx, al)) = per_scroll[mode_idx][scen] {
                println!("| {} | {SCROLL_FRAMES} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {} | {SCROLL_MSG_PER_SEC} | {panes} |", l, a, p50, p95, p99, mx, al);
            } else {
                println!("| {} | {SCROLL_FRAMES} | n/a | n/a | n/a | n/a | n/a | n/a | {SCROLL_MSG_PER_SEC} | {panes} |", l);
            }
            println!();
        }
    }
}
