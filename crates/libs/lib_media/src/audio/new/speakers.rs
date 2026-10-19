use crate::{
    audio::{
        OPUS_CAPTURE_FRAME_SIZE,
        new::mixer::{Mixer, SubMixerTrack, TRACK_BUFFER_SIZE},
    },
    clock::ClockWaiter,
};
use vibraudio::ringbuffer::BufferWriter;

#[cfg(target_arch = "wasm32")]
use lib_utils::runtime::tokio;
#[cfg(not(target_arch = "wasm32"))]
use lib_utils::thread;

#[cfg(not(target_arch = "wasm32"))]
pub struct SpeakersSinkHandle {
    #[allow(unused)]
    handle: thread::JoinHandle<()>,
}

#[cfg(target_arch = "wasm32")]
pub struct SpeakersSinkHandle {
    #[allow(unused)]
    handle: tokio::task::JoinHandle<()>,
}

pub struct SpeakersSink<const SIZE: usize> {
    waiter: ClockWaiter,
    mixer: Mixer,
    writer: BufferWriter<SIZE, f32>,
}

impl<const SIZE: usize> SpeakersSink<SIZE> {
    pub fn new(waiter: ClockWaiter, writer: BufferWriter<SIZE, f32>) -> Self {
        Self {
            waiter,
            mixer: Mixer::new(),
            writer,
        }
    }

    pub fn with_mic(mut self, track: SubMixerTrack) -> Self {
        self.mixer.add_mic(track);
        self
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn spawn(self) -> SpeakersSinkHandle {
        let handle = thread::spawn(move || {
            let _handle = vibraudio::thread::configure_audio_thread(
                vibraudio::thread::Priority::Critical,
                #[cfg(target_os = "windows")]
                vibraudio::thread::MmcssValue::Audio,
            );

            let mut mixer_buffer = [0.0; TRACK_BUFFER_SIZE];
            let capture_frame_size = OPUS_CAPTURE_FRAME_SIZE * 2;

            loop {
                if !self.waiter.wait_for_tick() {
                    break;
                }

                self.mixer.mix(&mut mixer_buffer);
                let _ = self.writer.write(&mixer_buffer[..capture_frame_size]);
            }
        });

        SpeakersSinkHandle { handle }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn spawn(self) -> SpeakersSinkHandle {
        let handle = tokio::spawn(async move {
            let mut mixer_buffer = [0.0; TRACK_BUFFER_SIZE];
            let capture_frame_size = OPUS_CAPTURE_FRAME_SIZE * 2;

            loop {
                if !self.waiter.wait_for_tick_async().await {
                    break;
                }

                self.mixer.mix(&mut mixer_buffer);
                let _ = self.writer.write(&mixer_buffer[..capture_frame_size]);
            }
        });

        SpeakersSinkHandle { handle }
    }
}
