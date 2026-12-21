//! Приёмник аудиокадров (`PlaybackSink`) с обработкой underrun.

use vibraudio::PlaybackFill;

use super::frame::PcmFrame;

/// Приёмник кадров для воспроизведения: копирует кадр в выходной буфер и обрабатывает underrun.
///
/// По умолчанию ([`PlaybackSink::new`]) при отсутствии кадра пишется тишина «как есть».
/// [`PlaybackSink::with_declick`] включает ту же политику, что и в `vibraudio` на всех
/// платформах: при обрыве звук плавно затухает, при возврате плавно нарастает (без щелчков).
#[derive(Debug, Default, Clone)]
pub struct PlaybackSink {
    rendered_frames: usize,
    underruns: usize,
    declick: Option<PlaybackFill>,
    channels: usize,
}

impl PlaybackSink {
    /// Приёмник без сглаживания (тишина при underrun).
    pub fn new() -> Self {
        Self {
            channels: 1,
            ..Self::default()
        }
    }

    /// Приёмник с общей для всех платформ политикой сглаживания underrun.
    pub fn with_declick() -> Self {
        Self {
            declick: Some(PlaybackFill::new()),
            ..Self::new()
        }
    }

    /// Копирует `frame` в `out` (хвост добивается тишиной) либо пишет тишину, если кадра нет.
    #[inline]
    pub fn render(&mut self, frame: Option<&PcmFrame>, out: &mut [f32]) {
        let Some(frame) = frame else {
            out.fill(0.0);
            self.underruns = self.underruns.saturating_add(1);
            self.finish(out, 0);
            return;
        };

        self.channels = frame.channels.as_usize().clamp(1, 2);
        let n = out.len().min(frame.samples.len());
        out[..n].copy_from_slice(&frame.samples[..n]);
        if n < out.len() {
            out[n..].fill(0.0);
        }
        self.rendered_frames = self.rendered_frames.saturating_add(1);
        self.finish(out, n / self.channels);
    }

    #[inline]
    fn finish(&mut self, out: &mut [f32], got_frames: usize) {
        if let Some(d) = self.declick.as_mut() {
            d.finish_block(out, self.channels, got_frames);
        }
    }

    /// Количество успешно отрисованных кадров.
    #[inline]
    pub fn rendered_frames(&self) -> usize {
        self.rendered_frames
    }

    /// Количество underrun (кадр отсутствовал).
    #[inline]
    pub fn underruns(&self) -> usize {
        self.underruns
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::frame::FramePool;
    use lib_protocol::{Identity, Slot, Ssrc};
    use lib_utils::test::target_test;
    use vibraudio::core::Channels;

    #[target_test]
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

    #[target_test]
    fn declick_fades_out_on_underrun_and_fades_in_on_resume() {
        let mut pool = FramePool::new(4, 64);
        let id = Identity(Ssrc(1), Slot(0));
        let mk = |pool: &mut FramePool| {
            pool.produce_frame(64, 48_000, Channels::Mono, id, |b| b.fill(0.6))
                .unwrap()
        };

        let mut sink = PlaybackSink::with_declick();
        let mut out = [0.0f32; 64];

        // прогрев: первый блок после тишины нарастает, второй идёт без изменений
        sink.render(Some(&mk(&mut pool)), &mut out);
        assert!(out[0] < 0.6);
        sink.render(Some(&mk(&mut pool)), &mut out);
        assert!(out.iter().all(|v| *v == 0.6));

        // underrun: плавное затухание от 0.6 до 0 вместо резкого нуля
        sink.render(None, &mut out);
        assert_eq!(sink.underruns(), 1);
        assert!(out[0] > 0.5 && out[0] <= 0.6);
        assert_eq!(out[63], 0.0);
        assert!(out.windows(2).all(|w| w[1] <= w[0]));
        let max_step = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(max_step < 0.05, "щелчок: шаг {max_step}");

        // дальше тишина
        sink.render(None, &mut out);
        assert!(out.iter().all(|v| *v == 0.0));

        // возврат данных: нарастание
        sink.render(Some(&mk(&mut pool)), &mut out);
        assert!(out[0] < 0.1);
        assert!(out[..32].windows(2).all(|w| w[1] >= w[0]));
    }

    #[target_test]
    fn plain_sink_keeps_hard_silence_behavior() {
        let mut sink = PlaybackSink::new();
        let mut out = [1.0f32; 8];
        sink.render(None, &mut out);
        assert_eq!(out, [0.0; 8]);
    }
}
