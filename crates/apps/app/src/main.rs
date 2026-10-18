use lib_utils::time::Duration;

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
use tracing::{error, info};

#[cfg(not(target_arch = "wasm32"))]
fn run_native() -> eframe::Result<()> {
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
        Box::new(|_cc| Ok(Box::new(VoxyApp::default()))),
    )
}

#[cfg(target_arch = "wasm32")]
fn run_wasm() -> eframe::Result<()> {
    use eframe::wasm_bindgen::JsCast;

    // Перенаправляем паники в консоль браузера
    console_error_panic_hook::set_once();

    wasm_bindgen_futures::spawn_local(async {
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
                Box::new(|_cc| Ok(Box::new(VoxyApp::default()))),
            )
            .await
            .expect("failed to start eframe");
    });

    Ok(())
}

fn run_app() -> eframe::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        return run_wasm();
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        return run_native();
    }

    unreachable!("should be one of the targets above")
}

async fn run_audio() -> Result<()> {
    #[cfg(target_arch = "wasm32")]
    let client = {
        const CERT_DER: &[u8] = include_bytes!("./../.certs/cert.der");

        QuicClient::with_cert_der(CERT_DER)?
    };

    #[cfg(not(target_arch = "wasm32"))]
    let client = QuicClient::new(std::path::Path::new(".certs/cert.pem")).unwrap();

    let session = client
        .connect("https://127.0.0.1:54321".parse().unwrap())
        .await
        .unwrap();

    info!("✅ Client connected");

    let timer = MediaClock::new(
        Duration::from_millis(20),
        lib_media::thread::Priority::Critical,
    );

    // 2. Аудио устройства
    let (mic_writer, mic_reader) = ringbuffer::create_pair::<4096, f32>();
    let (speakers_writer, speakers_reader) = ringbuffer::create_pair::<4096, f32>();

    let mic_config = AudioConfig::new(OPUS_SAMPLE_RATE as u32, Channels::Stereo, 10_000);
    let mut mic = Mic::new(mic_config)?;
    mic.run(
        mic_writer,
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    )?;

    let speakers_config = AudioConfig::new(OPUS_SAMPLE_RATE as u32, Channels::Stereo, 10_000);
    let mut speakers = Speakers::new(speakers_config)?;
    speakers.run(
        speakers_reader,
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    )?;

    // Bus
    let bus = Bus::spawn();

    // Mic source
    let mic_identity = Identity(Ssrc(1001), Slot(0));
    let _mic_source_handle = MicSource::new(
        mic_identity,
        timer.create_waiter(),
        mic_reader,
        bus.add_publisher(mic_identity)?,
    )
    .spawn();

    // -- NETWORK OUTPUT (one per every streaming slot)
    let net_out_identity0 = Identity(Ssrc(4001), Slot(0));
    let _net_sender_handle = NetworkSender::new(
        net_out_identity0,
        Datagram::new(session.clone()).with_opus(net_out_identity0.slot()),
        OpusEncoder::music_optimized()?,
        bus.add_subscriber(mic_identity, net_out_identity0)?,
        Channels::Stereo,
    )
    .spawn();

    // -- NETWORK INPUT (one per every streaming slot)
    // регистрируем NetReceivers
    let net_identity0 = Identity(Ssrc(2001), Slot(0));
    let net_receiver0 =
        NetReceiver::<1920>::spawn(net_identity0, bus.add_publisher(net_identity0)?);

    // Запускаем прослушивание сетевых пакетов
    let _net_source_handle = NetSource::new(Datagram::new(session.clone()))
        .with_receiver(net_identity0, net_receiver0)
        .spawn();

    // -- MIXER AND SPEAKERS
    let mixer_identity = Identity(Ssrc(3001), Slot(0));

    let mixer_identity0 = mixer_identity.with_slot(Slot(0));
    let (mixer0_writer, mixer0_reader) = ringbuffer::create_pair::<TRACK_BUFFER_SIZE, f32>();
    let _mixer0_handle = MixerReceiver::new(
        mixer_identity0,
        mixer0_writer,
        bus.add_subscriber(net_identity0, mixer_identity0)?,
    )
    .spawn();

    let _speakers_handle = SpeakersSink::new(timer.create_waiter(), speakers_writer)
        .with_mic(SubMixerTrack {
            identity: mixer_identity0,
            reader: mixer0_reader,
            volume: 1.0,
        })
        .spawn();

    session.closed().await;

    Ok(())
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

    let audio_handle = tokio::spawn(async move {
        if let Err(e) = run_audio().await {
            error!("audio error: {e}");
        }
    });

    run_app()?;

    audio_handle.await.unwrap();

    Ok(())
}
