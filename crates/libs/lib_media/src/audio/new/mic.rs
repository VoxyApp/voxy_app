use crate::{
    audio::{
        AudioFormat, AudioFrame, OPUS_CAPTURE_FRAME_SIZE, OPUS_SAMPLE_RATE, kind::AudioPublisher,
    },
    clock::ClockWaiter,
    ext::bytes::BytesMutExt,
};
use lib_protocol::{Identity, bytes::BytesMut};
use lib_utils::time::Timestamp;
use vibraudio::{core::Channels, ringbuffer::BufferReader};

#[cfg(target_arch = "wasm32")]
use lib_utils::runtime::tokio;
#[cfg(not(target_arch = "wasm32"))]
use lib_utils::thread;

#[cfg(not(target_arch = "wasm32"))]
pub struct MicSourceHandle {
    #[allow(unused)]
    handle: thread::JoinHandle<()>,
}

#[cfg(target_arch = "wasm32")]
pub struct MicSourceHandle {
    #[allow(unused)]
    handle: tokio::task::JoinHandle<()>,
}

pub struct MicSource<const SIZE: usize> {
    identity: Identity,
    waiter: ClockWaiter,
    reader: BufferReader<SIZE, f32>,
    sender: AudioPublisher,
}

impl<const SIZE: usize> MicSource<SIZE> {
    pub fn new(
        identity: Identity,
        waiter: ClockWaiter,
        reader: BufferReader<SIZE, f32>,
        sender: AudioPublisher,
    ) -> Self {
        Self {
            identity,
            waiter,
            reader,
            sender,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn spawn(self) -> MicSourceHandle {
        let handle = thread::spawn(move || {
            let _handle = vibraudio::thread::configure_audio_thread(
                vibraudio::thread::Priority::Critical,
                #[cfg(target_os = "windows")]
                vibraudio::thread::MmcssValue::Audio,
            );

            let capture_frame_size = OPUS_CAPTURE_FRAME_SIZE * Channels::Stereo.as_usize();
            let mut f32_buffer = [0.0f32; 3840];
            let mut bytes = BytesMut::with_capacity(capture_frame_size * 4);
            let mut seq = 0u32;

            loop {
                if !self.waiter.wait_for_tick() {
                    break;
                }

                let available = self.reader.available_data();

                if available >= capture_frame_size {
                    let samples = self.reader.read(&mut f32_buffer[..capture_frame_size]);
                    let _ = samples;
                } else {
                    f32_buffer[..capture_frame_size].fill(0.0);
                }

                bytes.clear();
                bytes.put_f32_slice(&f32_buffer[..capture_frame_size]);

                let audio_frame = AudioFrame {
                    samples: bytes.split().freeze(),
                    sample_rate: OPUS_SAMPLE_RATE,
                    channels: Channels::Stereo,
                    timestamp: Timestamp::unix_micros(),
                    seq,
                    typ: AudioFormat::F32,
                    identity: self.identity,
                };
                seq += 1;

                if let Err(e) = self.sender.publish(audio_frame) {
                    tracing::error!("MicPublisher: failed to send audio: {:?}", e);
                }
            }
        });

        MicSourceHandle { handle }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn spawn(self) -> MicSourceHandle {
        let handle = tokio::spawn(async move {
            let capture_frame_size = OPUS_CAPTURE_FRAME_SIZE * Channels::Stereo.as_usize();
            let mut f32_buffer = [0.0f32; 3840];
            let mut bytes = BytesMut::with_capacity(capture_frame_size * 4);
            let mut seq = 0u32;

            loop {
                if !self.waiter.wait_for_tick_async().await {
                    break;
                }

                let available = self.reader.available_data();

                if available >= capture_frame_size {
                    let samples = self.reader.read(&mut f32_buffer[..capture_frame_size]);
                    let _ = samples;
                } else {
                    f32_buffer[..capture_frame_size].fill(0.0);
                }

                bytes.clear();
                bytes.put_f32_slice(&f32_buffer[..capture_frame_size]);

                let audio_frame = AudioFrame {
                    samples: bytes.split().freeze(),
                    sample_rate: OPUS_SAMPLE_RATE,
                    channels: Channels::Stereo,
                    timestamp: Timestamp::unix_micros(),
                    seq,
                    typ: AudioFormat::F32,
                    identity: self.identity,
                };
                seq += 1;

                if let Err(e) = self.sender.publish(audio_frame) {
                    tracing::error!("MicPublisher: failed to send audio: {:?}", e);
                }
            }
        });

        MicSourceHandle { handle }
    }
}
