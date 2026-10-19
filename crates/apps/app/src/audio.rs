use crate::{Error, Result};
use lib_media::audio::OPUS_SAMPLE_RATE;
use lib_media::audio::encoder::opus::OpusEncoder;
use lib_media::audio::new::logger::AudioLogger;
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
use lib_utils::time::Duration;
use tracing::{error, info, warn};

pub async fn run_audio() -> Result<()> {
    #[cfg(target_arch = "wasm32")]
    let client = {
        const CERT_DER: &[u8] = include_bytes!("./../.certs/cert.der");
        QuicClient::with_cert_der(CERT_DER)?
    };

    #[cfg(not(target_arch = "wasm32"))]
    let client = QuicClient::new(std::path::Path::new(".certs/cert.pem")).map_err(Error::from)?;

    let session = client
        .connect("https://127.0.0.1:54321".parse().unwrap())
        .await
        .map_err(|e| {
            error!("connection failed: {e}");
            Error::from(e)
        })?;

    info!("✅ Client connected");

    let timer = MediaClock::new(
        Duration::from_millis(20),
        lib_media::thread::Priority::Critical,
    );

    // --- Аудио устройства ---
    let (mic_writer, mic_reader) = ringbuffer::create_pair::<4096, f32>();
    let (speakers_writer, speakers_reader) = ringbuffer::create_pair::<4096, f32>();

    let mic_config = AudioConfig::new(OPUS_SAMPLE_RATE as u32, Channels::Stereo, 10_000);
    let mut mic = Mic::new(mic_config)?;

    #[cfg(not(target_arch = "wasm32"))]
    mic.run(
        mic_writer,
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    )?;

    #[cfg(target_arch = "wasm32")]
    mic.run_async(
        mic_writer,
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    )
    .await?;

    let speakers_config = AudioConfig::new(OPUS_SAMPLE_RATE as u32, Channels::Stereo, 10_000);
    let mut speakers = Speakers::new(speakers_config)?;

    #[cfg(not(target_arch = "wasm32"))]
    speakers.run(
        speakers_reader,
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibraudio::thread::MmcssValue::Audio,
    )?;

    #[cfg(target_arch = "wasm32")]
    speakers
        .run_async(
            speakers_reader,
            Priority::Critical,
            #[cfg(target_os = "windows")]
            vibraudio::thread::MmcssValue::Audio,
        )
        .await?;

    // --- Шина ---
    let bus = Bus::spawn();

    // Mic publisher
    let mic_identity = Identity(Ssrc(1001), Slot(0));
    #[cfg(not(target_arch = "wasm32"))]
    let mic_publisher = bus.add_publisher(mic_identity)?;
    #[cfg(target_arch = "wasm32")]
    let mic_publisher = bus.add_publisher_async(mic_identity).await?;

    let _mic_source_handle = MicSource::new(
        mic_identity,
        timer.create_waiter(),
        mic_reader,
        mic_publisher,
    )
    .spawn();

    // --- NETWORK OUTPUT ---
    let net_out_identity0 = Identity(Ssrc(4001), Slot(0));
    #[cfg(not(target_arch = "wasm32"))]
    let net_sender_subscriber = bus.add_subscriber(mic_identity, net_out_identity0)?;
    #[cfg(target_arch = "wasm32")]
    let net_sender_subscriber = bus
        .add_subscriber_async(mic_identity, net_out_identity0)
        .await?;

    let _net_sender_handle = NetworkSender::new(
        net_out_identity0,
        Datagram::new(session.clone()).with_opus(net_out_identity0.slot()),
        OpusEncoder::music_optimized()?,
        net_sender_subscriber,
        Channels::Stereo,
    )
    .spawn();

    // --- NETWORK INPUT ---
    let net_identity0 = Identity(Ssrc(2001), Slot(0));
    #[cfg(not(target_arch = "wasm32"))]
    let net_receiver0 =
        NetReceiver::<1920>::spawn(net_identity0, bus.add_publisher(net_identity0)?);
    #[cfg(target_arch = "wasm32")]
    let net_receiver0 =
        NetReceiver::<1920>::spawn(net_identity0, bus.add_publisher_async(net_identity0).await?);

    let _net_source_handle = NetSource::new(Datagram::new(session.clone()))
        .with_receiver(net_identity0, net_receiver0)
        .spawn();

    // --- MIXER AND SPEAKERS ---
    let mixer_identity = Identity(Ssrc(3001), Slot(0));
    let mixer_identity0 = mixer_identity.with_slot(Slot(0));

    let (mixer0_writer, mixer0_reader) = ringbuffer::create_pair::<TRACK_BUFFER_SIZE, f32>();

    #[cfg(not(target_arch = "wasm32"))]
    let mixer_subscriber = bus.add_subscriber(net_identity0, mixer_identity0)?;
    #[cfg(target_arch = "wasm32")]
    let mixer_subscriber = bus
        .add_subscriber_async(net_identity0, mixer_identity0)
        .await?;

    let _mixer0_handle =
        MixerReceiver::new(mixer_identity0, mixer0_writer, mixer_subscriber).spawn();

    let _speakers_handle = SpeakersSink::new(timer.create_waiter(), speakers_writer)
        .with_mic(SubMixerTrack {
            identity: mixer_identity0,
            reader: mixer0_reader,
            volume: 1.0,
        })
        .spawn();

    let logger_identity = Identity(Ssrc(9001), Slot(0));
    let logger_identity0 = logger_identity.with_slot(Slot(0));

    let logger_handle0 = AudioLogger::new(
        logger_identity0,
        "net",
        bus.add_subscriber_async(net_identity0, logger_identity0)
            .await?,
    )
    .spawn();

    let logger_identity1 = logger_identity.with_slot(Slot(1));
    let logger_handle1 = AudioLogger::new(
        logger_identity1,
        "mic",
        bus.add_subscriber_async(mic_identity, logger_identity1)
            .await?,
    )
    .spawn();

    session.closed().await;

    Ok(())
}
