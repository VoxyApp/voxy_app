use std::{
    env,
    fs::File,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use lib_audio::{
    MicrophoneProcessor,
    bus::{
        AudioClock, AudioComponent,
        mixer::{Mixer, MixerTrack},
        publishers::{MicPublisher, Mp3Publisher},
        subscribers::SpeakersSubscriber,
        ult_bus::UltBus,
    },
    converters::AudioPipeline,
};
use lib_protocol::{Identity, Slot, Ssrc};
use lib_quic::tls::TlsLoader;
use tracing::{error, info};
use vibraudio::{
    core::{AudioConfig, Channels},
    devices::{Mic, Speakers},
    ringbuffer::create_pair,
    thread::Priority,
};

// ============================================================
// MAIN
// ============================================================

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let denoise = env::var("DENOISE").unwrap_or("true".to_string()) == "true";
    let num_clients: u32 = env::var("CLIENTS")
        .unwrap_or("1".to_string())
        .parse()
        .unwrap_or(1);

    println!("DENOISE: {denoise}");

    tracing_subscriber::fmt()
        .with_env_filter("info,lib_quic=debug")
        .init();

    TlsLoader::init_provider();

    let running = Arc::new(AtomicBool::new(true));
    let mut client_handles = Vec::new();

    for i in 1..=num_clients {
        let ssrc = Ssrc(1000 + i);
        let running = running.clone();

        let handle = tokio::spawn(async move {
            if let Err(e) = run_client(i, ssrc, denoise, running).await {
                error!("Error in client {i}: {e}");
            }
        });
        client_handles.push(handle);
    }

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;

    info!("⏹️ Shutting down...");
    running.store(false, Ordering::Relaxed);

    let _ = tokio::time::timeout(Duration::from_secs(3), async {
        for handle in client_handles {
            let _ = handle.await;
        }
    })
    .await;

    info!("✅ All clients finished");
    Ok(())
}

async fn run_client(
    client_id: u32,
    ssrc: Ssrc,
    denoise: bool,
    running: Arc<AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    info!("🎤 Client {} starting (SSRC={})", client_id, ssrc);

    let clock = AudioClock::new(Duration::from_millis(20), Priority::Critical);

    const SERVER_SSRC: Ssrc = Ssrc(2001);
    const CLIENT_SSRC: Ssrc = Ssrc(1001);

    const MIC_SLOT: Slot = Slot(0);
    const MP3_SLOT: Slot = Slot(1);

    let mic_identity = Identity(CLIENT_SSRC, MIC_SLOT);
    let mp3_identity = Identity(CLIENT_SSRC, MP3_SLOT);
    let speakers_identity1 = Identity(SERVER_SSRC, MIC_SLOT);
    let speakers_identity2 = Identity(SERVER_SSRC, MIC_SLOT);

    // 1. AudioBus
    let bus_handler = UltBus::spawn();

    // subscriptions
    let mic_sender = bus_handler.add_publisher(mic_identity);
    let mp3_sender = bus_handler.add_publisher(mp3_identity);

    let mic_receiver = bus_handler.add_subscriber(mic_identity, speakers_identity1);
    let mp3_receiver = bus_handler.add_subscriber(mp3_identity, speakers_identity2);

    let file = File::open("./audio/5.mp3")?;
    let mp3_publisher = Mp3Publisher::new(file, mp3_sender, clock.create_waiter(), mp3_identity);

    // 2. Аудио устройства
    let (mic_writer, mic_reader) = create_pair::<4096, f32>();
    let (speakers_writer, speakers_reader) = create_pair::<4096, f32>();

    let mic_config = AudioConfig::new(48000, Channels::Stereo, 10_000);
    let mut mic = Mic::new(mic_config)?;
    mic.run(
        mic_writer,
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    )?;

    let speakers_config = AudioConfig::new(48000, Channels::Stereo, 10_000);
    let mut speakers = Speakers::new(speakers_config)?;
    speakers.run(
        speakers_reader,
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    )?;

    let processor = if denoise {
        MicrophoneProcessor::denoise_plus()
    } else {
        MicrophoneProcessor::disabled()
    };

    // 3. Компоненты
    let mic_publisher = MicPublisher::new(
        48_000,
        Channels::Stereo,
        processor,
        mic_reader,
        mic_sender,
        clock.create_waiter(),
        mic_identity,
    );

    // Создаем MixerSubscribers
    let mut mixer = Mixer::new();
    let mixer_mic_writer = mixer.add_track(mic_identity, 1.0);
    let mic_track = MixerTrack::new(mic_receiver, mic_identity, mixer_mic_writer)?;

    let mixer_mp3_writer = mixer.add_track(mp3_identity, 0.05);
    let mp3_track = MixerTrack::new(mp3_receiver, mp3_identity, mixer_mp3_writer)?;

    // Запускаем динамики
    let speakers_subscriber = SpeakersSubscriber::new(
        speakers_writer,
        AudioPipeline::new(48_000, Channels::Stereo),
        clock.create_waiter(),
        48000,
        2,
        mixer,
    )?;

    // 4. Запуск
    info!("🚀 Starting audio components...");

    let mic_handle = mic_publisher.spawn(
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    );
    let mic_track_handle = mic_track.spawn(
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    );
    let speakers_handle = speakers_subscriber.spawn(
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    );

    let mp3_handle = mp3_publisher.spawn(
        Priority::Highest,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    );
    let mp3_track_handle = mp3_track.spawn(
        Priority::Highest,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    );

    // 5. Ждем
    info!("✅ All components started, waiting for Ctrl+C...");

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;

    info!("⏹️ Shutting down...");
    running.store(false, Ordering::Relaxed);

    // Ждем завершения
    let _ = mic_handle.join();
    let _ = speakers_handle.join();
    let _ = mic_track_handle.join();
    let _ = mp3_track_handle.join();
    let _ = mp3_handle.join();

    mic.stop();
    speakers.stop();

    info!("✅ Client {} finished", client_id);
    Ok(())
}
