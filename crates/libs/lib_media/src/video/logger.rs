//! Видео-логгер по образцу `audio::logger::AudioLogger`.

use lib_protocol::Identity;
use lib_utils::thread;
use tracing::{debug, info, warn};

use super::kind::VideoStream;

pub struct VideoLoggerHandle {
    #[allow(unused)]
    identity: Identity,
    #[allow(unused)]
    handle: thread::JoinHandle<()>,
}

pub struct VideoLogger {
    name: &'static str,
    identity: Identity,
    receiver: VideoStream,
}

impl VideoLogger {
    pub fn new(identity: Identity, name: &'static str, receiver: VideoStream) -> Self {
        Self {
            identity,
            name,
            receiver,
        }
    }

    pub fn spawn(self) -> VideoLoggerHandle {
        let handle = thread::spawn(move || {
            let identity = self.identity;
            let mut seq: u64 = 0;
            let mut total_bytes: u64 = 0;
            let mut last_log = std::time::Instant::now();

            info!(?identity, "🎬 VideoLogger started");

            while let Ok(frame) = self.receiver.recv() {
                seq += 1;
                total_bytes += frame.pixels.len() as u64;

                // Логируем ~раз в секунду при 30 fps, чтобы не спамить.
                if seq % 30 == 0 {
                    let elapsed = last_log.elapsed().as_secs_f64();
                    let fps = if elapsed > 0.0 { 30.0 / elapsed } else { 0.0 };
                    last_log = std::time::Instant::now();

                    // Быстрая проверка «есть ли картинка» — пик по сэмплам.
                    // Для YUYV: Y-байт чётный, U/V нечётный — берём Y.
                    let peak = frame.pixels.iter().step_by(2).copied().max().unwrap_or(0);
                    let any_nonzero = frame.pixels.iter().any(|&b| b != 0);

                    debug!(
                        ?identity,
                        seq,
                        width = frame.width,
                        height = frame.height,
                        stride = frame.stride,
                        format = ?frame.format,
                        bytes = frame.pixels.len(),
                        total_bytes,
                        peak,
                        any_nonzero,
                        fps_approx = format!("{fps:.1}").as_str(),
                        "🎬 {} frame",
                        self.name
                    );
                }
            }

            warn!(?identity, seq, total_bytes, "🎬 VideoLogger stopped");
        });

        VideoLoggerHandle {
            identity: self.identity,
            handle,
        }
    }
}
