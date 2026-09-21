use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use vibraudio::core::Channels;

pub struct BaseAudioPublisher {
    sample_rate: u32,
    channels: Channels,
    running: Arc<AtomicBool>,
}

impl BaseAudioPublisher {
    pub fn new(sample_rate: u32, channels: Channels) -> Self {
        Self {
            sample_rate,
            channels,
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub const fn channels(&self) -> Channels {
        self.channels
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn set_running(&self, value: bool) {
        self.running.store(value, Ordering::Relaxed);
    }
}
