use app::Result;
use app::voxy_ui::VoxyApp;
use eframe::egui;
use lib_media::runtime::*;
use tracing::info;

#[global_allocator]
#[cfg(any(debug_assertions, feature = "alloc-profiling"))]
static GLOBAL_ALLOC: voxy_common::alloc::tracker::CountingAllocator =
    voxy_common::alloc::tracker::CountingAllocator;

#[cfg(not(target_arch = "wasm32"))]
fn run_native(address: String) -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1480.0, 940.0])
            .with_title("Voxy Dock Demo"),
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: true,
            hardware_acceleration: eframe::egui_glow::HardwareAcceleration::Preferred,
            shader_version: None,
        },
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "Voxy Dock Demo",
        native_options,
        Box::new(move |cc| Ok(Box::new(VoxyApp::new(cc, address)))),
    )
}

#[cfg(target_arch = "wasm32")]
fn run_wasm(address: String) -> eframe::Result<()> {
    use eframe::wasm_bindgen::JsCast;
    use web_sys::js_sys;

    // Перенаправляем паники в консоль браузера
    console_error_panic_hook::set_once();

    js_sys::futures::spawn_local(async {
        let document = web_sys::window().unwrap().document().unwrap();
        let canvas = document
            .get_element_by_id("the_canvas_id")
            .unwrap()
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .unwrap();

        let runner = eframe::WebRunner::new();
        runner
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|cc| Ok(Box::new(VoxyApp::new(cc, address)))),
            )
            .await
            .expect("failed to start eframe");
    });

    Ok(())
}

fn run_app(address: String) -> eframe::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        return run_wasm(address);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        return run_native(address);
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    #[cfg(not(target_arch = "wasm32"))]
    tracing_subscriber::fmt()
        .with_env_filter("debug")
        .without_time()
        .init();

    #[cfg(target_arch = "wasm32")]
    tracing_wasm::set_as_global_default();

    let address = option_env!("ADDRESS")
        .unwrap_or("https://127.0.0.1:54321")
        .to_string();

    info!("SFU on address: {}", address);

    run_app(address)?;

    Ok(())
}
