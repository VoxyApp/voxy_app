use crate::bus::mixer::Mixer;
use crate::bus::{AudioClockWaiter, AudioComponent, Error, FRAME_SIZE, Result};
use crate::converters::AudioPipeline;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use vibraudio::ringbuffer::BufferWriter;

pub struct SpeakersSubscriber<const SIZE: usize> {
    speakers_writer: BufferWriter<SIZE, f32>,
    pipeline: AudioPipeline,
    running: Arc<AtomicBool>,
    clock: AudioClockWaiter,
    #[allow(unused)]
    sample_rate: usize,
    channels: u16,
    mixer: Mixer,
}

impl<const SIZE: usize> SpeakersSubscriber<SIZE> {
    pub fn new(
        speakers_writer: BufferWriter<SIZE, f32>,
        pipeline: AudioPipeline,
        clock: AudioClockWaiter,
        sample_rate: usize,
        channels: u16,
        mixer: Mixer,
    ) -> Result<Self> {
        Ok(Self {
            speakers_writer,
            pipeline,
            running: Arc::new(AtomicBool::new(false)),
            clock,
            sample_rate,
            channels,
            mixer,
        })
    }
}

impl<const SIZE: usize> AudioComponent for SpeakersSubscriber<SIZE> {
    type Error = Error;

    fn run(&mut self) -> Result<()> {
        let mut mixed_buffer = [0.0f32; FRAME_SIZE * 4];
        let mut converted_buffer = [0.0f32; 8192];

        let frame_size = FRAME_SIZE * self.channels as usize;

        self.running.store(true, Ordering::Relaxed);

        while self.running.load(Ordering::Relaxed) {
            if !self.clock.wait_for_tick() {
                break;
            }

            self.mixer.mix(&mut mixed_buffer);

            if let Some(converted) = self
                .pipeline
                .process(&mixed_buffer[..frame_size], &mut converted_buffer)
            {
                let _ = self.speakers_writer.write(converted);
            }
        }

        self.running.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn stop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    fn display_name() -> &'static str {
        "Speakers Subscriber"
    }
}
