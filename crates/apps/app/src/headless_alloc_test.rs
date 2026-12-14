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

    /// Один замер: подпись, сценарий (раскладка открытых чатов) и какие ленты листаются:
    /// `(номер чата по порядку, px/кадр)`. Пустой список — статика (ничего не листается).
    struct Run {
        label: String,
        scenario: usize,
        scrolling: Vec<(usize, f32)>,
        /// Нырять вверх по истории (не разворачиваться у верха), а не ходить туда-сюда.
        dive: bool,
    }

    /// Результат замера: время кадра в мс (UI + тесселяция) и аллокации по кадрам.
    struct Measured {
        times: Vec<f64>,
        allocs: Vec<u64>,
        /// Сколько пикселей реально проехала первая листаемая лента и её максимальное смещение:
        /// если это ~0, лента не листалась (мало контента или смещение не применяется).
        travel_px: f64,
        max_offset: f32,
    }

    /// Первые кадры сценария — прогрев (атлас шрифтов, раскладка, подгрузка истории): в
    /// статистику не идут, иначе `max` показывает только разовый старт.
    const WARMUP_FRAMES: usize = 30;
    /// Бюджет кадра при 60 FPS, мс.
    const BUDGET_MS: f64 = 16.6;
    /// 48 px на сообщение при 60 FPS: px/кадр = сообщений/с × 48 / 60.
    const fn px_per_frame(msgs_per_sec: f32) -> f32 {
        msgs_per_sec * 48.0 / 60.0
    }

    fn measure_run(
        app: &mut VoxyApp,
        ctx: &egui::Context,
        raw_input: &egui::RawInput,
        time_sec: &mut f64,
        run: &Run,
        frames: usize,
    ) -> Measured {
        scenario::apply(app, run.scenario);
        // Листаются именно эти чаты (по id, не по порядку отрисовки): скорость у каждого своя,
        // смещение копится в самой ленте и разворачивается у границ.
        app.state.chats.bench_scroll.clear();
        let ids: Vec<u64> = app.state.data.chats().chats.iter().map(|c| c.id).collect();
        for &(chat_idx, px) in &run.scrolling {
            if let Some(&id) = ids.get(chat_idx) {
                app.state
                    .chats
                    .bench_scroll
                    .insert(
                        id,
                        if run.dive {
                            crate::voxy_ui::BenchFeedScroll::dive(px)
                        } else {
                            crate::voxy_ui::BenchFeedScroll::new(px)
                        },
                    );
            }
        }

        let mut out = Measured {
            times: Vec::with_capacity(frames),
            allocs: Vec::with_capacity(frames),
            travel_px: 0.0,
            max_offset: 0.0,
        };
        let tracked = run
            .scrolling
            .first()
            .and_then(|&(i, _)| ids.get(i).copied());
        let mut prev_offset: Option<f32> = None;
        for f in 0..WARMUP_FRAMES + frames {
            *time_sec += 1.0 / 60.0;
            let mut input = raw_input.clone();
            input.time = Some(*time_sec);
            let before = tracker::thread_snapshot();
            let t0 = Instant::now();
            let mut output = ctx.run_ui(input, |ui| {
                app.tick_logic(ui.ctx());
                app.draw_ui(ui);
            });
            // Дельты текстур тестовый «бэкенд» не применяет: без `clear` egui паникует при drop.
            output.textures_delta.clear();
            // Тесселяция — заметная часть реального кадра: без неё замер её не видит.
            let ppp = output.pixels_per_point;
            let _jobs = ctx.tessellate(output.shapes, ppp);
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let after = tracker::thread_snapshot();
            // Не копим верхние скоупы кадра.
            let mut dummy = [ScopeStat { name: "", count: 0, bytes: 0 }; 1];
            let _ = tracker::take_frame_top_scopes(&mut dummy);
            if f < WARMUP_FRAMES {
                continue;
            }
            let offset = tracked
                .and_then(|id| app.state.chats.bench_scroll.get(&id))
                .and_then(|s| s.offset);
            if let (Some(now), Some(prev)) = (offset, prev_offset) {
                out.travel_px += f64::from((now - prev).abs());
            }
            if let Some(now) = offset {
                out.max_offset = out.max_offset.max(now);
            }
            prev_offset = offset;
            out.times.push(ms);
            out.allocs.push(after.count.saturating_sub(before.count));
        }
        out
    }

    struct Summary {
        avg: f64,
        p50: f64,
        p95: f64,
        p99: f64,
        max: f64,
        over_budget: usize,
        allocs: u64,
        travel_px: f64,
        max_offset: f32,
    }

    fn summarize(m: &Measured) -> Summary {
        let mut sorted = m.times.clone();
        sorted.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Less));
        let n = sorted.len();
        let at = |q: usize| sorted[(n * q / 100).min(n - 1)];
        Summary {
            avg: sorted.iter().sum::<f64>() / n as f64,
            p50: sorted[n / 2],
            p95: at(95),
            p99: at(99),
            max: sorted[n - 1],
            over_budget: sorted.iter().filter(|&&v| v > BUDGET_MS).count(),
            allocs: m.allocs.iter().sum::<u64>() / m.allocs.len() as u64,
            travel_px: m.travel_px,
            max_offset: m.max_offset,
        }
    }

    /// Текстовый график времени кадра: корзина = максимум кадров в ней, чтобы разовый спайк не
    /// терялся при сжатии. Шкала 0..33.3 мс (две полоски бюджета кадра), выше — `█`.
    fn sparkline(times: &[f64], width: usize) -> String {
        const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
        const TOP_MS: f64 = 33.3;
        let bucket = times.len().div_ceil(width).max(1);
        times
            .chunks(bucket)
            .map(|c| {
                let m = c.iter().copied().fold(0.0_f64, f64::max);
                let i = ((m / TOP_MS) * 7.0).round().clamp(0.0, 7.0) as usize;
                BARS[i]
            })
            .collect()
    }

    /// Время кадра и аллокации: статика всех экранов + прокрутка при разном числе открытых и
    /// листаемых чатов с разными скоростями. По каждому кадру пишется CSV (`VOXY_BENCH_CSV`,
    /// по умолчанию `target/bench_frames.csv`) — по нему строится график и видны спайки.
    #[tokio::test]
    async fn bench_baseline_static_and_scroll_to_file() {
        use std::io::Write as _;

        let (ctx, raw_input) = {
            let cc = egui::Context::default();
            let mut ri = egui::RawInput::default();
            ri.screen_rect = Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            ));
            ri.time = Some(0.0);
            (cc, ri)
        };
        let mut app = VoxyApp::new_with_ctx(&ctx, "127.0.0.1:0".to_string());
        app.alloc_hud.set_visible(false);
        let mut time_sec = 0.0f64;

        const STATIC_FRAMES: usize = 300;
        const SCROLL_FRAMES: usize = 600;

        let static_runs: Vec<Run> = (0..BENCH_SCENARIO_COUNT)
            .map(|i| Run {
                label: scenario::label(i).to_owned(),
                scenario: i,
                scrolling: Vec::new(),
                dive: false,
            })
            .collect();

        // Скорости разных лент (сообщений/с): медленно читают, нормально, быстро, очень быстро.
        let speeds = [px_per_frame(30.0), px_per_frame(15.0), px_per_frame(60.0), px_per_frame(120.0)];
        let mut scroll_runs: Vec<Run> = Vec::new();
        // Все открытые чаты листаются одновременно (1, 2, 3 открытых).
        for (n, scen) in [(1usize, 4usize), (2, 7), (3, 8)] {
            scroll_runs.push(Run {
                label: format!("открыто {n}, листаются все {n}"),
                scenario: scen,
                scrolling: (0..n).map(|i| (i, speeds[i])).collect(),
                dive: false,
            });
        }
        // Открыто 4 (сетка 2×2), листаются 1, 2, 3, 4 одновременно, у каждой своя скорость.
        for k in 1..=4usize {
            scroll_runs.push(Run {
                label: format!("открыто 4, листаются {k}"),
                scenario: 9,
                scrolling: (0..k).map(|i| (i, speeds[i])).collect(),
                dive: false,
            });
        }
        // Одна лента из четырёх листается медленно / нормально / быстро.
        for (name, msgs) in [("медленно 7 сообщ/с", 7.5), ("нормально 30 сообщ/с", 30.0), ("быстро 120 сообщ/с", 120.0)] {
            scroll_runs.push(Run {
                label: format!("открыто 4, листается 1 ({name})"),
                scenario: 9,
                scrolling: vec![(0, px_per_frame(msgs))],
                dive: false,
            });
        }
        // Нырок вверх по истории (3000 сообщений в моке): подгрузка страниц, окна, вытеснение.
        for (name, msgs) in [("быстро 120 сообщ/с", 120.0), ("очень быстро 300 сообщ/с", 300.0)] {
            scroll_runs.push(Run {
                label: format!("открыто 4, ныряет вверх 1 ({name})"),
                scenario: 9,
                scrolling: vec![(0, px_per_frame(msgs))],
                dive: true,
            });
            scroll_runs.push(Run {
                label: format!("открыто 4, ныряют вверх все 4 ({name})"),
                scenario: 9,
                scrolling: (0..4).map(|i| (i, px_per_frame(msgs))).collect(),
                dive: true,
            });
        }

        let csv_path = std::env::var("VOXY_BENCH_CSV").unwrap_or_else(|_| {
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../../target/bench_frames.csv").to_owned()
        });
        let mut csv = std::fs::File::create(&csv_path).ok();
        if let Some(f) = csv.as_mut() {
            let _ = writeln!(f, "run,kind,frame,ms,allocs");
        }

        let mut rows: Vec<(String, &'static str, usize, Summary, String)> = Vec::new();
        for (kind, runs, frames) in [
            ("static", &static_runs, STATIC_FRAMES),
            ("scroll", &scroll_runs, SCROLL_FRAMES),
        ] {
            for run in runs {
                let m = measure_run(&mut app, &ctx, &raw_input, &mut time_sec, run, frames);
                if let Some(f) = csv.as_mut() {
                    for (i, (t, a)) in m.times.iter().zip(&m.allocs).enumerate() {
                        let _ = writeln!(f, "\"{}\",{kind},{i},{t:.4},{a}", run.label);
                    }
                }
                let spark = sparkline(&m.times, 100);
                rows.push((run.label.clone(), kind, frames, summarize(&m), spark));
            }
        }

        println!("# Frame time (UI + tessellation) and allocs per frame");
        println!("# warmup {WARMUP_FRAMES} frames skipped; budget {BUDGET_MS} ms; per-frame CSV: {csv_path}");
        for kind in ["static", "scroll"] {
            println!();
            println!("## {kind}");
            println!("| run | frames | avg | p50 | p95 | p99 | max | >{BUDGET_MS}ms | allocs/f | travel px | max offset |");
            println!("|---|---|---|---|---|---|---|---|---|---|---|");
            for (label, k, frames, s, _) in rows.iter().filter(|r| r.1 == kind) {
                let _ = k;
                println!(
                    "| {label} | {frames} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {} | {} | {:.0} | {:.0} |",
                    s.avg, s.p50, s.p95, s.p99, s.max, s.over_budget, s.allocs, s.travel_px, s.max_offset
                );
            }
        }
        println!();
        println!("## spikes (per-frame time, scale 0..33.3 ms, bucket = max of its frames)");
        for (label, _, _, _, spark) in &rows {
            println!("{spark}  {label}");
        }
    }
}
