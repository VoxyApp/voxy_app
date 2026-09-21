use crate::{
    Result,
    bus::{
        AudioClock, AudioClockWaiter,
        ult_bus::{Identity, PubBusSender, UltBus},
    },
    converters::resampler::Resampler,
    encoder::opus::OpusEncoder,
    new::{
        mic::MicSource,
        mixer::{MixerReceiver, SubMixerTrack},
        net::{NetReceiver, NetSource, NetworkSender},
        speakers::SpeakersSink,
    },
};
use lib_protocol::bytes::BytesMut;
use lib_quic::{
    Ssrc,
    client::QuicClient,
    datagram::{Datagram, Slot},
    tls::TlsLoader,
};
use mixer::TRACK_BUFFER_SIZE;
use std::{env, fs::File, io::BufReader, path::Path, thread, time::Duration};
use tracing::info;
use vibraudio::{
    core::{AudioConfig, Channels},
    devices::{Mic, Speakers},
    mp3::decoder::Mp3StreamDecoder,
    ringbuffer::{self, create_pair},
    thread::Priority,
};

mod mic;
mod mixer;
mod net;
mod speakers;

pub struct Mp3SourceHandle {
    handle: thread::JoinHandle<Result<()>>,
}

pub struct Mp3Source {
    identity: Identity,
    waiter: AudioClockWaiter,
    decoder: Mp3StreamDecoder<BufReader<File>>,
    sender: PubBusSender,
}

impl Mp3Source {
    pub fn new(
        identity: Identity,
        file: File,
        waiter: AudioClockWaiter,
        sender: PubBusSender,
    ) -> Self {
        Self {
            identity,
            waiter,
            decoder: Mp3StreamDecoder::new(BufReader::new(file)),
            sender,
        }
    }

    pub fn spawn(mut self) -> Mp3SourceHandle {
        let handle = thread::spawn(move || {
            let capture_frame_size = (48_000 * 20 / 1000) * Channels::Stereo.as_usize();

            let mut accumulator = BytesMut::with_capacity(capture_frame_size * 4 * 3);
            let mut pcm_buffer = [0i16; 1152 * 2];

            loop {
                match self.decoder.decode_next_frame(&mut pcm_buffer) {
                    Ok(info) => {}
                    Err(vibraudio::core::Error::EndOfInput) => {
                        break;
                    }
                    Err(vibraudio::core::Error::DecodeFailed) => continue,
                    Err(e) => {
                        return Err(crate::Error::Mp3(format!("decode error: {:?}", e)));
                    }
                }
            }

            Ok(())
        });

        Mp3SourceHandle { handle }
    }
}

pub async fn tst() -> Result<()> {
    let address = env::var("ADDRESS").unwrap_or("127.0.0.1:54321".to_string());

    tracing_subscriber::fmt()
        .with_env_filter("info,lib_quic=debug")
        .init();

    TlsLoader::init_provider();

    let bus = UltBus::spawn();

    let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
    let connection = client
        .connect(address.parse().unwrap(), "localhost")
        .await
        .unwrap();

    info!("✅ Client connected");

    let timer = AudioClock::new(Duration::from_millis(20), Priority::Critical);

    // 2. Аудио устройства
    let (mic_writer, mic_reader) = create_pair::<{ 4096 }, f32>();
    let (speakers_writer, speakers_reader) = create_pair::<{ 4096 }, f32>();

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

    // Mic source
    let mic_identity = Identity(Ssrc(1001), Slot::new(0));
    let _mic_source_handle = MicSource::new(
        mic_identity,
        timer.create_waiter(),
        mic_reader,
        bus.add_publisher(mic_identity),
    )
    .spawn();

    // Mp3Source
    let mp3_identity = Identity(Ssrc(1001), Slot::new(1));

    // -- NETWORK OUTPUT (one per every streaming slot)
    let net_out_identity0 = Identity(Ssrc(4001), Slot::new(0));
    let _net_sender_handle = NetworkSender::new(
        net_out_identity0,
        Datagram::new(connection.clone()).with_opus(net_out_identity0.slot()),
        OpusEncoder::music_optimized()?,
        bus.add_subscriber(mic_identity, net_out_identity0),
        Channels::Stereo,
    )
    .spawn();

    // -- NETWORK INPUT (one per every streaming slot)
    // регистрируем NetReceivers
    let net_identity0 = Identity(Ssrc(2001), Slot::new(0));
    let net_receiver0 = NetReceiver::<1920>::spawn(net_identity0, bus.add_publisher(net_identity0));

    // Запускаем прослушивание сетевых пакетов
    let _net_source_handle = NetSource::new(Datagram::new(connection))
        .with_receiver(net_identity0, net_receiver0)
        .spawn();

    // -- MIXER AND SPEAKERS
    let mixer_identity = Identity(Ssrc(3001), Slot::new(0));

    let mixer_identity0 = mixer_identity.with_slot(Slot::new(0));
    let (mixer0_writer, mixer0_reader) = ringbuffer::create_pair::<TRACK_BUFFER_SIZE, f32>();
    let _mixer0_handle = MixerReceiver::new(
        mixer_identity0,
        mixer0_writer,
        bus.add_subscriber(net_identity0, mixer_identity0),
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
