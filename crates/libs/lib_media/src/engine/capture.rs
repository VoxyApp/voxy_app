//! Источник аудиокадров (`CaptureSource`) поверх предвыделенного [`FramePool`].

use lib_protocol::Identity;
use vibraudio::core::Channels;

use super::frame::{FramePool, PcmFrame};

/// Источник аудиокадров (capture).
///
/// Упаковывает входные сэмплы в предвыделенный [`FramePool`] без аллокаций
/// на RT-пути и проставляет монотонные `timestamp` и `seq`.
pub struct CaptureSource {
    pool: FramePool,
    sample_rate: u32,
    channels: Channels,
    identity: Identity,
    timestamp: u64,
    seq: u32,
}

impl CaptureSource {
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

        self.timestamp = self.timestamp.saturating_add(frame.samples.len() as u64);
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
}
