use std::env;

use app::docked::VoxyApp;
use app::{Error, Result};
use eframe::{SurfaceConfig, egui};
use lib_media::audio::OPUS_SAMPLE_RATE;
use lib_media::audio::encoder::opus::OpusEncoder;
use lib_media::audio::new::mic::MicSource;
use lib_media::audio::new::mixer::{MixerReceiver, SubMixerTrack, TRACK_BUFFER_SIZE};
use lib_media::audio::new::net::{NetReceiver, NetSource, NetworkSender};
use lib_media::audio::new::speakers::SpeakersSink;
use lib_media::clock::MediaClock;
use lib_media::vibraudio::core::{AudioConfig, Channels};
use lib_media::vibraudio::devices::{Mic, Speakers};
use lib_media::vibraudio::ringbuffer;
use lib_media::vibraudio::thread::Priority;
use lib_media::{bus::Bus, runtime::*};
use lib_media::{runtime::*, vibraudio};
use lib_protocol::{Identity, Slot, Ssrc};
use lib_quic::client::QuicClient;
use lib_quic::datagram::Datagram;
use lib_utils::thread;
use lib_utils::time::Duration;
use tracing::{error, info};

#[cfg(not(target_arch = "wasm32"))]
fn run_native(app: VoxyApp) -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 700.0])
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
        Box::new(|_cc| Ok(Box::new(app))),
    )
}

#[cfg(target_arch = "wasm32")]
fn run_wasm(app: VoxyApp) -> eframe::Result<()> {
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
                Box::new(|_cc| Ok(Box::new(app))),
            )
            .await
            .expect("failed to start eframe");
    });

    Ok(())
}

fn run_app(app: VoxyApp) -> eframe::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        return run_wasm(app);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        return run_native(app);
    }

    unreachable!("should be one of the targets above")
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

    let app = VoxyApp::default().with_address(address);

    run_app(app)?;

    Ok(())
}
