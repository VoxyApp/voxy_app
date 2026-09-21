use crate::{
    bus::{
        AudioClockWaiter, AudioFormat, AudioFrame,
        ult_bus::{Identity, PubBusSender},
    },
    ext::BytesMutExt,
};
use lib_protocol::bytes::BytesMut;
use std::{
    thread,
    time::{SystemTime, UNIX_EPOCH},
};
use vibraudio::{core::Channels, ringbuffer::BufferReader};

pub struct MicSourceHandle {
    #[allow(unused)]
    handle: thread::JoinHandle<()>,
}

pub struct MicSource<const SIZE: usize> {
    identity: Identity,
    waiter: AudioClockWaiter,
    reader: BufferReader<SIZE, f32>,
    sender: PubBusSender,
}

impl<const SIZE: usize> MicSource<SIZE> {
    pub fn new(
        identity: Identity,
        waiter: AudioClockWaiter,
        reader: BufferReader<SIZE, f32>,
        sender: PubBusSender,
    ) -> Self {
        Self {
            identity,
            waiter,
            reader,
            sender,
        }
    }

    pub fn spawn(self) -> MicSourceHandle {
        let handle = thread::spawn(move || {
            let _handle = vibraudio::thread::configure_audio_thread(
                vibraudio::thread::Priority::Critical,
                #[cfg(target_os = "windows")]
                vibraudio::thread::MmcssValue::Audio,
            );

            let capture_frame_size = (48_000 * 20 / 1000) * Channels::Stereo.as_usize();

            let mut f32_buffer = [0.0f32; 3840];

            let mut bytes = BytesMut::with_capacity(capture_frame_size * 4);
            let mut seq = 0u32;

            loop {
                // Ждем такт
                if !self.waiter.wait_for_tick() {
                    break;
                }

                // Проверяем данные
                let available = self.reader.available_data();

                if available >= capture_frame_size {
                    // Есть данные — читаем и обрабатываем
                    let samples = self.reader.read(&mut f32_buffer[..capture_frame_size]);

                    if samples == capture_frame_size {
                        // self.processor
                        // .process(&mut f32_buffer[..capture_frame_size]);
                    }
                } else {
                    // Заполняем нулями (тишина)
                    f32_buffer[..capture_frame_size].fill(0.0);
                }

                // Сериализуем и отправляем (одинаково для данных и silence)
                bytes.clear();
                bytes.put_f32_slice(&f32_buffer[..capture_frame_size]);

                let audio_frame = AudioFrame {
                    data: bytes.split().freeze(),
                    sample_rate: 48_000,
                    channels: Channels::Stereo,
                    timestamp: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap()
                        .as_micros() as u64,
                    seq,
                    typ: AudioFormat::F32,
                    identity: self.identity,
                };
                seq += 1;

                if let Err(e) = self.sender.send_audio(audio_frame) {
                    tracing::error!("MicPublisher: failed to send audio: {:?}", e);
                }
            }
        });

        MicSourceHandle { handle }
    }
}
