use std::sync::atomic::{AtomicUsize, Ordering};

use super::frame::PcmFrame;

/// Приёмник аудиокадров (playback sink).
/// Отдаёт сэмплы в выходной буфер устройства; при отсутствии кадра пишет тишину
/// и инкрементирует счётчик `underruns`.
#[derive(Debug, Default)]
pub struct PlaybackSink {
    rendered_frames: usize,
    underruns: AtomicUsize,
}

impl PlaybackSink {
    pub fn new() -> Self {
        Self::default()
    }

    /// Записывает кадр в выходной буфер `out`.
    /// Если `frame` равен `None` (underrun), заполняет `out` нулями.
    #[inline]
    pub fn render(&mut self, frame: Option<&PcmFrame>, out: &mut [f32]) {
        let Some(frame) = frame else {
            out.fill(0.0);
            self.underruns.fetch_add(1, Ordering::Relaxed);
            return;
        };

        let n = out.len().min(frame.samples.len());
        out[..n].copy_from_slice(&frame.samples[..n]);
        if n < out.len() {
            out[n..].fill(0.0);
        }
        self.rendered_frames = self.rendered_frames.saturating_add(1);
    }

    #[inline]
    pub fn rendered_frames(&self) -> usize {
        self.rendered_frames
    }

    #[inline]
    pub fn underruns(&self) -> usize {
        self.underruns.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::frame::FramePool;
    use lib_protocol::{Identity, Slot, Ssrc};
    use vibraudio::core::Channels;

    #[test]
    fn playback_renders_frame_and_fills_silence_on_underrun() {
        let mut pool = FramePool::new(2, 4);
        let frame = pool
            .produce_frame(
                4,
                48_000,
                Channels::Mono,
                Identity(Ssrc(1), Slot(0)),
                |buf| {
                    buf.copy_from_slice(&[0.1, 0.2, 0.3, 0.4]);
                },
            )
            .unwrap();

        let mut sink = PlaybackSink::new();
        let mut out = [0.0f32; 4];

        sink.render(Some(&frame), &mut out);
        assert_eq!(out, [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(sink.rendered_frames(), 1);
        assert_eq!(sink.underruns(), 0);

        sink.render(None, &mut out);
        assert_eq!(out, [0.0; 4]);
        assert_eq!(sink.underruns(), 1);
    }
}
