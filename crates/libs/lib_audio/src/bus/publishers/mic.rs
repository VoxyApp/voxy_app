use crate::MicrophoneProcessor;
use crate::bus::kind::AudioPublisher;
use crate::bus::{
    AudioClockWaiter, AudioComponent, AudioPublisherTrait, BaseAudioPublisher, Error, Result,
};
use crate::bus::{AudioFormat, AudioFrame};
use crate::ext::BytesMutExt;
use lib_protocol::Identity;
use lib_protocol::bytes::BytesMut;
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{error, info, warn};
use vibraudio::core::Channels;
use vibraudio::ringbuffer::BufferReader;

const MAX_FRAME_SIZE: usize = 3840; // 96kHz * 20ms * 2ch

pub struct MicPublisher<const SIZE: usize> {
    base: BaseAudioPublisher,
    reader: BufferReader<SIZE, f32>,
    sender: AudioPublisher,
    processor: MicrophoneProcessor,
    clock: AudioClockWaiter,
    identity: Identity,
}

impl<const SIZE: usize> MicPublisher<SIZE> {
    pub fn new(
        sample_rate: u32,
        channels: Channels,
        processor: MicrophoneProcessor,
        reader: BufferReader<SIZE, f32>,
        sender: AudioPublisher,
        clock: AudioClockWaiter,
        identity: Identity,
    ) -> Self {
        Self {
            base: BaseAudioPublisher::new(sample_rate, channels),
            reader,
            sender,
            processor,
            clock,
            identity,
        }
    }
}

impl<const SIZE: usize> AudioPublisherTrait for MicPublisher<SIZE> {
    fn sample_rate(&self) -> u32 {
        self.base.sample_rate()
    }

    fn channels(&self) -> Channels {
        self.base.channels()
    }
}

impl<const SIZE: usize> AudioComponent for MicPublisher<SIZE> {
    type Error = Error;

    fn run(&mut self) -> Result<()> {
        let capture_frame_size =
            (self.base.sample_rate() * 20 / 1000) as usize * self.base.channels() as usize;

        let mut f32_buffer = [0.0f32; MAX_FRAME_SIZE];

        let mut bytes = BytesMut::with_capacity(capture_frame_size * 4);
        let mut seq = 0u32;
        let mut silence_frames = 0u32;

        self.base.set_running(true);

        while self.base.is_running() {
            // Ждем такт
            if !self.clock.wait_for_tick() {
                break;
            }

            // Проверяем данные
            let available = self.reader.available_data();

            if available >= capture_frame_size {
                // Есть данные — читаем и обрабатываем
                let samples = self.reader.read(&mut f32_buffer[..capture_frame_size]);

                if samples == capture_frame_size {
                    self.processor
                        .process(&mut f32_buffer[..capture_frame_size]);
                }
            } else {
                // Нет данных — отправляем silence
                silence_frames += 1;

                if silence_frames % 50 == 0 {
                    warn!(
                        "MicPublisher: sending silence ({} < {}), total silence frames: {}",
                        available, capture_frame_size, silence_frames
                    );
                }

                // Заполняем нулями (тишина)
                f32_buffer[..capture_frame_size].fill(0.0);
            }

            // Сериализуем и отправляем (одинаково для данных и silence)
            bytes.clear();
            bytes.put_f32_slice(&f32_buffer[..capture_frame_size]);

            let audio_frame = AudioFrame {
                samples: bytes.split().freeze(),
                sample_rate: self.base.sample_rate(),
                channels: self.base.channels(),
                timestamp: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_micros() as u64,
                seq,
                typ: AudioFormat::F32,
                identity: self.identity,
            };
            seq += 1;

            if let Err(e) = self.sender.publish(audio_frame) {
                error!("MicPublisher: failed to send audio: {:?}", e);
            }
        }

        self.base.set_running(false);
        info!(
            "MicPublisher stopped, frames sent: {}, silence frames: {}",
            seq, silence_frames
        );
        Ok(())
    }

    fn stop(&mut self) {
        self.base.set_running(false);
    }

    fn is_running(&self) -> bool {
        self.base.is_running()
    }

    fn display_name() -> &'static str {
        "Mic Publisher"
    }
}
