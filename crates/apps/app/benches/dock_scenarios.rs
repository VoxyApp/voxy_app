// crates/apps/app/benches/dock_scenarios.rs
use app::voxy_ui::{
    VoxyApp,
    bench::scenario::{self, BENCH_SCENARIO_COUNT},
};
use criterion::{Criterion, criterion_group, criterion_main};
use egui::{Context, Pos2, RawInput, Rect, vec2};

fn bench_all_scenarios(c: &mut Criterion) {
    // Рантайм должен пережить app и все итерации бенча — не заворачивайте его в блок.
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to build tokio runtime");

    // Устанавливаем рантайм как текущий для этого потока:
    // tokio::spawn / Handle::current() внутри VoxyApp перестанут паниковать.
    let _guard = rt.enter();

    let ctx = Context::default();
    let base_input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))),
        ..Default::default()
    };
    let mut app = VoxyApp::new_with_ctx(&ctx, "127.0.0.1:0".to_string());
    let mut t = 1.0_f64;

    for idx in 0..BENCH_SCENARIO_COUNT {
        let label = scenario::label(idx);
        c.bench_function(label, |b| {
            scenario::apply(&mut app, idx);

            // Прогрев
            for _ in 0..5 {
                t += 1.0 / 75.0;
                let mut inp = base_input.clone();
                inp.time = Some(t);
                let mut out = ctx.run_ui(inp, |ui| {
                    app.tick_logic(ui.ctx());
                    app.draw_ui(ui);
                });
                out.textures_delta.clear();
            }

            b.iter(|| {
                t += 1.0 / 75.0;
                let mut inp = base_input.clone();
                inp.time = Some(t);
                let mut out = ctx.run_ui(inp, |ui| {
                    app.tick_logic(ui.ctx());
                    app.draw_ui(ui);
                });
                out.textures_delta.clear();
            });
        });
    }
}

criterion_group!(benches, bench_all_scenarios);
criterion_main!(benches);
