//! Источник аудиокадров (`CaptureSource`) поверх предвыделенного [`FramePool`].

use lib_protocol::Identity;
use vibraudio::core::Channels;

use super::frame::{FramePool, PcmFrame};

/// Источник аудиокадров (capture).
///
/// Упаковывает входные сэмплы в предвыделенный [`FramePool`] без аллокаций
/// на RT-пути и проставляет монотонные `timestamp` (позиция в медиапотоке, отсчётов на канал) и `seq`.
pub struct CaptureSource {
    pool: FramePool,
    sample_rate: u32,
    channels: Channels,
    identity: Identity,
    timestamp: u64,
    seq: u32,
}

impl CaptureSource {
    /// Учитывает `frames` отсчётов (на канал), реально прошедших во времени, но не попавших в
    /// кадры (например, старый захват, сброшенный ради ограничения задержки). Без этого позиция
    /// в медиапотоке отставала бы от реального времени.
    pub fn skip_frames(&mut self, frames: u64) {
        self.timestamp = self.timestamp.saturating_add(frames);
    }

    /// Текущая позиция в медиапотоке (отсчётов на канал).
    pub fn position(&self) -> u64 {
        self.timestamp
    }

    /// Создаёт новый источник захвата с заданным пулом и метаданными потока.
    pub fn new(pool: FramePool, sample_rate: u32, channels: Channels, identity: Identity) -> Self {
        Self {
            pool,
            sample_rate,
            channels,
            identity,
            timestamp: 0,
            seq: 0,
        }
    }

    /// Захватывает один кадр длиной `len`, заполняя буфер через замыкание `fill`.
    ///
    /// Возвращает `None`, если пул временно исчерпан.
    #[inline]
    pub fn capture_with<F>(&mut self, len: usize, fill: F) -> Option<PcmFrame>
    where
        F: FnOnce(&mut [f32]),
    {
        let mut frame =
            self.pool
                .produce_frame(len, self.sample_rate, self.channels, self.identity, fill)?;

        frame.timestamp = self.timestamp;
        frame.seq = self.seq;

        // Позиция считается в отсчётах НА КАНАЛ (как RTP), а не в интерлив-сэмплах.
        let per_channel = (frame.samples.len() / self.channels.as_usize().max(1)) as u64;
        self.timestamp = self.timestamp.saturating_add(per_channel);
        self.seq = self.seq.wrapping_add(1);
        Some(frame)
    }

    /// Захватывает кадр, копируя данные из готового среза `src`.
    #[inline]
    pub fn capture_slice(&mut self, src: &[f32]) -> Option<PcmFrame> {
        self.capture_with(src.len(), |dst| {
            let n = dst.len().min(src.len());
            dst[..n].copy_from_slice(&src[..n]);
        })
    }

    /// Количество случаев исчерпания пула кадров.
    #[inline]
    pub fn exhausted_count(&self) -> usize {
        self.pool.exhausted_count()
    }

    /// Идентификатор источника, проставляемый на каждый захваченный кадр.
    #[inline]
    pub fn identity(&self) -> Identity {
        self.identity
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_protocol::{Slot, Ssrc};
    use lib_utils::test::target_test;

    #[target_test]
    fn capture_stamps_monotonic_timestamp_and_seq() {
        let pool = FramePool::new(4, 480);
        let id = Identity(Ssrc(7), Slot(0));
        let mut cap = CaptureSource::new(pool, 48_000, Channels::Mono, id);

        let f0 = cap.capture_with(480, |buf| buf.fill(0.25)).unwrap();
        let f1 = cap.capture_with(480, |buf| buf.fill(0.5)).unwrap();

        assert_eq!(f0.identity, id);
        assert_eq!(f0.timestamp, 0);
        assert_eq!(f0.seq, 0);

        assert_eq!(f1.timestamp, 480);
        assert_eq!(f1.seq, 1);
    }

    #[target_test]
    fn position_counts_frames_per_channel_not_interleaved_samples() {
        // Регресс: для стерео позиция росла вдвое быстрее (считались интерлив-сэмплы).
        let pool = FramePool::new(4, 1920);
        let mut cap =
            CaptureSource::new(pool, 48_000, Channels::Stereo, Identity(Ssrc(1), Slot(0)));
        let f0 = cap.capture_slice(&[0.0; 1920]).unwrap();
        let f1 = cap.capture_slice(&[0.0; 1920]).unwrap();
        assert_eq!((f0.timestamp, f1.timestamp), (0, 960));
        assert_eq!(cap.position(), 1920);
    }

    #[target_test]
    fn skipped_frames_advance_the_position() {
        let pool = FramePool::new(4, 960);
        let mut cap = CaptureSource::new(pool, 48_000, Channels::Mono, Identity(Ssrc(1), Slot(0)));
        cap.capture_slice(&[0.0; 960]).unwrap();
        cap.skip_frames(480); // сброшено 10 мс старого захвата
        let f = cap.capture_slice(&[0.0; 960]).unwrap();
        assert_eq!(f.timestamp, 960 + 480);
    }
}
