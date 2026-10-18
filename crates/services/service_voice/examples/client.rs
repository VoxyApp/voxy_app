use lib_common::runtime::tokio;
use lib_media::audio::encoder::opus::OpusEncoder;
use lib_media::audio::new::mic::MicSource;
use lib_media::audio::new::mixer::{MixerReceiver, SubMixerTrack, TRACK_BUFFER_SIZE};
use lib_media::audio::new::net::{NetReceiver, NetSource, NetworkSender};
use lib_media::audio::new::speakers::SpeakersSink;
use lib_media::audio::{AudioComponent, OPUS_SAMPLE_RATE};
use lib_media::bus::Bus;
use lib_media::clock::{ClockWaiter, MediaClock};
use lib_media::{Error, Result};
use lib_protocol::{Identity, Slot, Ssrc};
use lib_quic::datagram::Datagram;
use lib_quic::{client::QuicClient, tls::TlsLoader};
use std::{
    env,
    fs::File,
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tracing::{error, info};
use vibraudio::ringbuffer;
use vibraudio::{
    core::{AudioConfig, Channels},
    devices::{Mic, Speakers},
    ringbuffer::create_pair,
    thread::Priority,
};

#[tokio::main]
pub async fn main() -> Result<()> {
    let address = env::var("ADDRESS").unwrap_or("https://127.0.0.1:54321".to_string());

    tracing_subscriber::fmt().with_env_filter("debug").init();

    TlsLoader::init_provider();

    let bus = Bus::spawn();

    #[cfg(target_arch = "wasm32")]
    let client = QuicClient::new().unwrap();

    #[cfg(not(target_arch = "wasm32"))]
    let client = QuicClient::new(std::path::Path::new(".certs/cert.pem")).unwrap();

    let connection = client
        .connect(address.as_str().parse().unwrap())
        .await
        .unwrap();

    info!("✅ Client connected");

    let timer = MediaClock::new(Duration::from_millis(20), lib_thread::Priority::Critical);

    // 2. Аудио устройства
    let (mic_writer, mic_reader) = create_pair::<4096, f32>();
    let (speakers_writer, speakers_reader) = create_pair::<4096, f32>();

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

    // Mic source
    let mic_identity = Identity(Ssrc(1001), Slot(0));
    let _mic_source_handle = MicSource::new(
        mic_identity,
        timer.create_waiter(),
        mic_reader,
        bus.add_publisher(mic_identity)?,
    )
    .spawn();

    // Mp3Source
    let _mp3_identity = Identity(Ssrc(1001), Slot(1));

    // -- NETWORK OUTPUT (one per every streaming slot)
    let net_out_identity0 = Identity(Ssrc(4001), Slot(0));
    let _net_sender_handle = NetworkSender::new(
        net_out_identity0,
        Datagram::new(connection.clone()).with_opus(net_out_identity0.slot()),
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
    let _net_source_handle = NetSource::new(Datagram::new(connection))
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

    let mut line = String::new();
    _ = std::io::stdin().read_line(&mut line);

    Ok(())
}
