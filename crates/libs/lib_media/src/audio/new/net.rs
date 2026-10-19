use crate::audio::kind::AudioStreamAsync;
use crate::audio::{OPUS_MAX_PACKET_SIZE, OPUS_SAMPLE_RATE};
use crate::runtime::tokio;
use crate::{
    Result,
    audio::{
        AudioFormat, AudioFrame,
        converters::channel::{ChannelConverter, ChannelConverterTrait},
        decoder::{
            AudioDecoder,
            opus::{OpusDecoder, OpusDecoderConfig},
        },
        encoder::{AudioEncoder, opus::OpusEncoder},
        kind::{AudioPublisher, AudioStream},
        processing,
    },
    ext::bytes::BytesExt,
};
use crossfire::{Rx, Tx};
use lib_protocol::{Identity, bytes::BytesMut};
use lib_quic::datagram::ReceivedDatagram;
use lib_quic::datagram::{Datagram, DatagramType};
use std::collections::HashMap;
use tracing::warn;
use vibraudio::{
    core::Channels,
    thread::{Priority, set_thread_priority},
};

#[cfg(not(target_arch = "wasm32"))]
use lib_utils::thread;

pub type DatagramReceiver = Rx<crossfire::spsc::Array<ReceivedDatagram>>;
pub type DatagramSender = Tx<crossfire::spsc::Array<ReceivedDatagram>>;

fn datagram_pair(size: usize) -> (DatagramSender, DatagramReceiver) {
    crossfire::spsc::bounded_blocking::<ReceivedDatagram>(size)
}

// net -> app
pub struct NetSource {
    dgram: Datagram,
    receivers: HashMap<Identity, NetReceiverHandle>,
}

pub struct NetSourceHandle {
    handle: tokio::task::JoinHandle<()>,
}

impl NetSource {
    pub fn new(dgram: Datagram) -> Self {
        Self {
            dgram,
            receivers: HashMap::new(),
        }
    }

    pub fn with_receiver(mut self, identity: Identity, handle: NetReceiverHandle) -> Self {
        self.receivers.insert(identity, handle);
        self
    }

    pub fn spawn(self) -> NetSourceHandle {
        let handle = tokio::spawn(async move {
            loop {
                if let Some(dtg) = self.dgram.receive().await {
                    match dtg.typ {
                        DatagramType::Voice => {
                            let identity = dtg.identity;

                            if let Some(receiver) = self.receivers.get(&identity) {
                                match receiver.tx.send(dtg) {
                                    Ok(_) => {}
                                    Err(_e) => {
                                        tracing::warn!(
                                            "failed to send dtg from NetSource to NetReceiver({:?})",
                                            identity
                                        )
                                    }
                                }
                            }
                        }
                        _ => {
                            warn!("unhandled DatagramType")
                        }
                    }
                }
            }
        });

        NetSourceHandle { handle }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub struct NetReceiverHandle {
    handle: thread::JoinHandle<()>,
    tx: DatagramSender,
    identity: Identity,
}

#[cfg(target_arch = "wasm32")]
pub struct NetReceiverHandle {
    handle: tokio::task::JoinHandle<()>,
    tx: DatagramSender,
    identity: Identity,
}

// One per every network slot
pub struct NetReceiver<const FRAME_SIZE: usize> {
    identity: Identity,
    // net -> bus
    send: AudioPublisher,
    // incoming datagrams
    recv: DatagramReceiver,
    audio_jitter: processing::jitter::JitterBuffer<FRAME_SIZE>,
    net_jitter: lib_quic::datagram::jitter::JitterBuffer,
    decoder: OpusDecoder,
}

impl<const FRAME_SIZE: usize> NetReceiver<FRAME_SIZE> {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn spawn(identity: Identity, audio_tx: AudioPublisher) -> NetReceiverHandle {
        let (tx, rx) = datagram_pair(100);

        let handle = thread::spawn(move || {
            let _handle = vibraudio::thread::configure_audio_thread(
                vibraudio::thread::Priority::Critical,
                #[cfg(target_os = "windows")]
                vibraudio::thread::MmcssValue::Audio,
            );

            let mut net_jitter = lib_quic::datagram::jitter::JitterBuffer::new(16);
            let mut decoder = OpusDecoder::new(&OpusDecoderConfig::stereo_48khz()).unwrap();
            let mut audio_jitter = processing::jitter::JitterBuffer::<FRAME_SIZE>::new();

            let mut bytes = BytesMut::with_capacity(FRAME_SIZE * 4);

            while let Ok(dtg) = rx.recv() {
                for dtg in net_jitter.push(dtg) {
                    if let Ok((decoded, bytes)) =
                        decoder.decode_bytes::<FRAME_SIZE>(&dtg.data, &mut bytes)
                    {
                        if decoded == FRAME_SIZE {
                            let frame = AudioFrame {
                                samples: bytes,
                                sample_rate: OPUS_SAMPLE_RATE,
                                channels: Channels::Stereo,
                                timestamp: dtg.timestamp as u64,
                                seq: dtg.sequence,
                                typ: AudioFormat::F32,
                                identity,
                            };

                            audio_jitter.push(frame);
                        }
                    };

                    while let Some(frame) = audio_jitter.pop() {
                        let _ = audio_tx.publish(frame);
                    }
                }
            }
        });

        NetReceiverHandle {
            handle,
            tx,
            identity,
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn spawn(identity: Identity, audio_tx: AudioPublisher) -> NetReceiverHandle {
        let (tx, rx) = datagram_pair(100);

        let handle = tokio::spawn(async move {
            let mut net_jitter = lib_quic::datagram::jitter::JitterBuffer::new(16);
            let mut decoder = OpusDecoder::new(&OpusDecoderConfig::stereo_48khz()).unwrap();
            let mut audio_jitter = processing::jitter::JitterBuffer::<FRAME_SIZE>::new();

            let mut bytes = BytesMut::with_capacity(FRAME_SIZE * 4);
            let rx_async = rx.into_async();

            while let Ok(dtg) = rx_async.recv().await {
                for dtg in net_jitter.push(dtg) {
                    if let Ok((decoded, bytes)) =
                        decoder.decode_bytes::<FRAME_SIZE>(&dtg.data, &mut bytes)
                    {
                        if decoded == FRAME_SIZE {
                            let frame = AudioFrame {
                                samples: bytes,
                                sample_rate: OPUS_SAMPLE_RATE,
                                channels: Channels::Stereo,
                                timestamp: dtg.timestamp as u64,
                                seq: dtg.sequence,
                                typ: AudioFormat::F32,
                                identity,
                            };

                            audio_jitter.push(frame);
                        }
                    };

                    while let Some(frame) = audio_jitter.pop() {
                        let _ = audio_tx.publish(frame);
                    }
                }
            }
        });

        NetReceiverHandle {
            handle,
            tx,
            identity,
        }
    }
}

pub struct NetworkSenderHandle {
    handle: tokio::task::JoinHandle<()>,
}

pub struct NetworkSender {
    identity: Identity,
    dtg_send: Datagram,
    encoder: OpusEncoder,
    one_to_two: ChannelConverter,
    two_to_one: ChannelConverter,
    target_channels: Channels,
    receiver: AudioStreamAsync,
}

impl NetworkSender {
    pub fn new(
        identity: Identity,
        dtg_send: Datagram,
        encoder: OpusEncoder,
        receiver: AudioStream,
        target_channels: Channels,
    ) -> Self {
        Self {
            identity,
            dtg_send,
            encoder,
            one_to_two: ChannelConverter::new(Channels::Mono, Channels::Stereo),
            two_to_one: ChannelConverter::new(Channels::Stereo, Channels::Mono),
            target_channels,
            receiver: receiver.into_async(),
        }
    }

    async fn encode_send(
        &mut self,
        converted: &[f32],
        opus_buffer: &mut [u8],
        identity: Identity,
    ) -> Result<()> {
        let encoded = self.encoder.encode(converted, opus_buffer)?;
        self.dtg_send
            .send_opus(&opus_buffer[..encoded], identity)
            .await?;

        Ok(())
    }

    pub fn spawn(mut self) -> NetworkSenderHandle {
        let handle = tokio::spawn(async move {
            let mut output = [0.0f32; 8192];
            let mut opus_buffer = [0u8; OPUS_MAX_PACKET_SIZE];
            let mut frames_sent = 0u64;

            while let Ok(frame) = self.receiver.recv().await {
                if frame.sample_rate != OPUS_SAMPLE_RATE {
                    tracing::warn!("Expected 48_000 sample rate from bus");
                    continue;
                }

                let result = match (frame.channels, self.target_channels) {
                    (Channels::Mono, Channels::Stereo) => {
                        let converted = self
                            .one_to_two
                            .process(frame.samples.as_f32_slice(), &mut output);

                        self.encode_send(&output[..converted], &mut opus_buffer, frame.identity)
                    }
                    (Channels::Stereo, Channels::Mono) => {
                        let converted = self
                            .two_to_one
                            .process(frame.samples.as_f32_slice(), &mut output);

                        self.encode_send(&output[..converted], &mut opus_buffer, frame.identity)
                    }
                    (a, b) if a == b => self.encode_send(
                        frame.samples.as_f32_slice(),
                        &mut opus_buffer,
                        frame.identity,
                    ),
                    (_, _) => unreachable!("only mono or stereo sound supported"),
                };

                match result.await {
                    Ok(_) => {
                        frames_sent += 1;
                        if frames_sent % 250 == 0 {
                            tracing::info!("📤 Sent {} frames", frames_sent);
                        }
                    }
                    Err(e) => tracing::warn!("Failed to send packet: {}", e),
                }
            }
        });

        NetworkSenderHandle { handle }
    }
}
