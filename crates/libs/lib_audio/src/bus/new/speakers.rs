use crate::{
    bus::AudioClockWaiter,
    bus::new::mixer::{Mixer, SubMixerTrack, TRACK_BUFFER_SIZE},
};
use std::thread;
use vibraudio::ringbuffer::BufferWriter;

pub struct SpeakersSinkHandle {
    #[allow(unused)]
    handle: thread::JoinHandle<()>,
}

pub struct SpeakersSink<const SIZE: usize> {
    waiter: AudioClockWaiter,
    mixer: Mixer,
    writer: BufferWriter<SIZE, f32>,
}

impl<const SIZE: usize> SpeakersSink<SIZE> {
    pub fn new(waiter: AudioClockWaiter, writer: BufferWriter<SIZE, f32>) -> Self {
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

    pub fn spawn(self) -> SpeakersSinkHandle {
        let handle = thread::spawn(move || {
            let _handle = vibraudio::thread::configure_audio_thread(
                vibraudio::thread::Priority::Critical,
                #[cfg(target_os = "windows")]
                vibraudio::thread::MmcssValue::Audio,
            );

            let mut mixer_buffer = [0.0; TRACK_BUFFER_SIZE];
            let capture_frame_size = (48_000 * 20 / 1000) * 2;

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
}
