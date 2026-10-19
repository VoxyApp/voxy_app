use crate::audio::kind::AudioStream;
use lib_protocol::Identity;
use lib_utils::thread;
use tracing::{debug, info, warn};

pub struct AudioLoggerHandle {
    #[allow(unused)]
    identity: Identity,
    #[allow(unused)]
    handle: thread::JoinHandle<()>,
}

pub struct AudioLogger {
    name: &'static str,
    identity: Identity,
    receiver: AudioStream,
}

impl AudioLogger {
    pub fn new(identity: Identity, name: &'static str, receiver: AudioStream) -> Self {
        Self {
            identity,
            name,
            receiver,
        }
    }

    pub fn spawn(self) -> AudioLoggerHandle {
        let handle = thread::spawn(move || {
            let identity = self.identity;
            let mut seq: u64 = 0;
            let mut total_samples: u64 = 0;

            info!(?identity, "🎧 AudioLogger started");

            while let Ok(frame) = self.receiver.recv() {
                seq += 1;

                let channels = frame.channels as usize;
                let samples = frame.samples.len();
                let frames = if channels > 0 { samples / channels } else { 0 };

                // Пиковое значение по всем сэмплам (грубо, для проверки «есть ли сигнал»)
                let peak = frame
                    .samples
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .fold(0.0f32, |acc, s| acc.max(s.abs()));

                total_samples += samples as u64;

                // Логируем не каждый фрейм, чтобы не заспамить консоль
                if seq % 50 == 0 && peak > 0.01 {
                    debug!(
                        ?identity,
                        seq,
                        frames,
                        samples,
                        sample_rate = frame.sample_rate,
                        channels,
                        peak = format!("{peak:.4}").as_str(),
                        total_samples,
                        "🎧 {} frame",
                        self.name
                    );
                }

                if seq % 500 == 0 {
                    info!(
                        ?identity,
                        seq,
                        total_samples,
                        peak = format!("{peak:.4}").as_str(),
                        "🎧 {} summary",
                        self.name,
                    );
                }
            }

            warn!(?identity, seq, total_samples, "🎧 AudioLogger stopped");
        });

        AudioLoggerHandle {
            identity: self.identity,
            handle,
        }
    }
}
