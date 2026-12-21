//! Аудио-pipeline. Принимает уже установленную `Session`,
//! использует её для сетевого трафика. Своё соединение НЕ создаёт.

use crate::Result;

use lib_media::audio::OPUS_SAMPLE_RATE;
use lib_media::audio::encoder::opus::OpusEncoder;
use lib_media::audio::kind::{AudioBus, AudioBusHandler};
use lib_media::audio::new::logger::{AudioLogger, AudioLoggerHandle};
use lib_media::audio::new::mic::{MicSource, MicSourceHandle};
use lib_media::audio::new::mixer::{
    MixerReceiver, MixerReceiverHandle, SubMixerTrack, TRACK_BUFFER_SIZE,
};
use lib_media::audio::new::net::{
    NetReceiver, NetSource, NetSourceHandle, NetworkSender, NetworkSenderHandle,
};
use lib_media::audio::new::speakers::{SpeakersSink, SpeakersSinkHandle};
use lib_media::clock::MediaClock;
use lib_media::vibraudio;
use lib_media::vibraudio::core::{AudioConfig, Channels};
use lib_media::vibraudio::devices::{Mic, Speakers};
use lib_media::vibraudio::ringbuffer as audio_rb;
use lib_media::vibraudio::thread::Priority;
use lib_protocol::{Identity, Slot, Ssrc};
use lib_transport::datagram::Datagram;
use lib_transport::{DatagramTransport, StreamTransport};
use lib_utils::time::Duration;

const AUDIO_RING: usize = 4096;

pub struct AudioRig {
    _audio_bus: AudioBusHandler,
    _mic: Mic<f32>,
    _speakers: Speakers<f32>,
    _mic_source: MicSourceHandle,
    _speakers_sink: SpeakersSinkHandle,
    _mixer: MixerReceiverHandle,
    _net_sender: NetworkSenderHandle,
    _net_source: NetSourceHandle,
    _audio_logger_net: AudioLoggerHandle,
    _audio_logger_mic: AudioLoggerHandle,
}

pub async fn run_audio<T: StreamTransport + DatagramTransport + Clone>(
    transport: T,
) -> Result<AudioRig> {
    let audio_timer = MediaClock::new(
        Duration::from_millis(20),
        lib_media::thread::Priority::Critical,
    );

    let (mic_writer, mic_reader) = audio_rb::create_pair::<AUDIO_RING, f32>();
    let (speakers_writer, speakers_reader) = audio_rb::create_pair::<AUDIO_RING, f32>();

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

    let audio_bus: AudioBusHandler = AudioBus::spawn();

    let mic_identity = Identity(Ssrc(1001), Slot(0));
    let mic_publisher = audio_bus.add_publisher_async(mic_identity).await?;

    let mic_source = MicSource::new(
        mic_identity,
        audio_timer.create_waiter(),
        mic_reader,
        mic_publisher,
    )
    .spawn();

    let net_out_identity = Identity(Ssrc(4001), Slot(0));
    let net_sender_subscriber = audio_bus
        .add_subscriber_async(mic_identity, net_out_identity)
        .await?;

    let net_sender = NetworkSender::new(
        net_out_identity,
        Datagram::new(transport.clone()).with_opus(net_out_identity.slot()),
        OpusEncoder::music_optimized()?,
        net_sender_subscriber,
        Channels::Stereo,
    )
    .spawn();

    let net_identity = Identity(Ssrc(2001), Slot(0));
    let net_publisher = audio_bus.add_publisher_async(net_identity).await?;
    let net_receiver = NetReceiver::<1920>::spawn(net_identity, net_publisher);

    let net_source = NetSource::new(Datagram::new(transport.clone()))
        .with_receiver(net_identity, net_receiver)
        .spawn();

    let mixer_identity = Identity(Ssrc(3001), Slot(0)).with_slot(Slot(0));
    let (mixer_writer, mixer_reader) = audio_rb::create_pair::<TRACK_BUFFER_SIZE, f32>();

    let mixer_subscriber = audio_bus
        .add_subscriber_async(net_identity, mixer_identity)
        .await?;
    let mixer = MixerReceiver::new(mixer_identity, mixer_writer, mixer_subscriber).spawn();

    let speakers_sink = SpeakersSink::new(audio_timer.create_waiter(), speakers_writer)
        .with_mic(SubMixerTrack {
            identity: mixer_identity,
            reader: mixer_reader,
            volume: 1.0,
        })
        .spawn();

    let audio_logger_id = Identity(Ssrc(9001), Slot(0));
    let audio_logger_net = AudioLogger::new(
        audio_logger_id.with_slot(Slot(0)),
        "net",
        audio_bus
            .add_subscriber_async(net_identity, audio_logger_id.with_slot(Slot(0)))
            .await?,
    )
    .spawn();

    let audio_logger_mic = AudioLogger::new(
        audio_logger_id.with_slot(Slot(1)),
        "mic",
        audio_bus
            .add_subscriber_async(mic_identity, audio_logger_id.with_slot(Slot(1)))
            .await?,
    )
    .spawn();

    Ok(AudioRig {
        _audio_bus: audio_bus,
        _mic: mic,
        _speakers: speakers,
        _mic_source: mic_source,
        _speakers_sink: speakers_sink,
        _mixer: mixer,
        _net_sender: net_sender,
        _net_source: net_source,
        _audio_logger_net: audio_logger_net,
        _audio_logger_mic: audio_logger_mic,
    })
}
