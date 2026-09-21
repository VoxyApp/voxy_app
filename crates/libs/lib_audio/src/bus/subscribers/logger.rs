use crate::bus::ult_bus::AudioReceiver;
use crate::bus::{AudioComponent, Error, Result};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tracing::info;

pub struct LoggerSubscriber {
    receiver: AudioReceiver,
    client_id: u32,
    running: Arc<AtomicBool>,
}

impl LoggerSubscriber {
    pub fn new(receiver: AudioReceiver, client_id: u32) -> Result<Self> {
        Ok(Self {
            receiver,
            client_id,
            running: Arc::new(AtomicBool::new(false)),
        })
    }
}

impl AudioComponent for LoggerSubscriber {
    type Error = Error;

    fn run(&mut self) -> Result<()> {
        let mut total_packets = 0u64;
        let mut total_samples = 0u64;
        let mut lost_packets = 0u32;
        let mut last_seq = 0u32;
        let mut last_log = Instant::now();

        self.running.store(true, Ordering::Relaxed);

        while self.running.load(Ordering::Relaxed) {
            if let Ok(frame) = self.receiver.recv() {
                total_packets += 1;
                total_samples += frame.sample_count() as u64;

                if last_seq > 0 && frame.seq > last_seq + 1 {
                    lost_packets += frame.seq - last_seq - 1;
                }
                last_seq = frame.seq;

                if last_log.elapsed() >= Duration::from_secs(1) {
                    info!(
                        "📦 [CLIENT {}] Incoming audio: {} pkts/s, {} samples/s, lost: {}",
                        self.client_id, total_packets, total_samples, lost_packets
                    );
                    total_packets = 0;
                    total_samples = 0;
                    lost_packets = 0;
                    last_log = Instant::now();
                }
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
        "Logger Subscriber"
    }
}
