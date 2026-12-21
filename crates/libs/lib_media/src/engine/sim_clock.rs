//! Детерминированные часы ([`SimClock`]) для тестов и симуляции аудио-пайплайна.

/// Детерминированные часы, двигающие время шагами по одному кадру
/// без `sleep` и джиттера планировщика ОС.
#[derive(Debug, Clone)]
pub struct SimClock {
    sample_rate: u32,
    frame_samples: usize,
    frame_index: u64,
    seq: u32,
}

impl SimClock {
    /// Создаёт часы для заданных частоты дискретизации и размера кадра.
    ///
    /// # Panics
    /// Паникует, если `sample_rate == 0` или `frame_samples == 0`.
    pub fn new(sample_rate: u32, frame_samples: usize) -> Self {
        assert!(sample_rate > 0, "sample_rate must be > 0");
        assert!(frame_samples > 0, "frame_samples must be > 0");
        Self {
            sample_rate,
            frame_samples,
            frame_index: 0,
            seq: 0,
        }
    }

    /// Возвращает текущие `(timestamp_in_samples, seq)` и сдвигает часы на один кадр.
    #[inline]
    pub fn advance(&mut self) -> (u64, u32) {
        let ts = self.frame_index.saturating_mul(self.frame_samples as u64);
        let seq = self.seq;
        self.frame_index = self.frame_index.saturating_add(1);
        self.seq = self.seq.wrapping_add(1);
        (ts, seq)
    }

    /// Текущее время в сэмплах.
    #[inline]
    pub fn now_samples(&self) -> u64 {
        self.frame_index.saturating_mul(self.frame_samples as u64)
    }

    /// Текущее время в миллисекундах.
    #[inline]
    pub fn now_ms(&self) -> u64 {
        self.now_samples()
            .saturating_mul(1_000)
            .saturating_div(u64::from(self.sample_rate))
    }

    /// Индекс следующего кадра.
    #[inline]
    pub fn frame_index(&self) -> u64 {
        self.frame_index
    }

    /// Частота дискретизации (Гц).
    #[inline]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Количество сэмплов в одном кадре.
    #[inline]
    pub fn frame_samples(&self) -> usize {
        self.frame_samples
    }
}

#[cfg(test)]
mod tests {
    use lib_utils::test::target_test;

    use super::*;

    #[target_test]
    fn sim_clock_advances_deterministically() {
        let mut clock = SimClock::new(48_000, 960);

        let (ts0, seq0) = clock.advance();
        assert_eq!((ts0, seq0), (0, 0));
        assert_eq!(clock.now_ms(), 20);

        let (ts1, seq1) = clock.advance();
        assert_eq!((ts1, seq1), (960, 1));
        assert_eq!(clock.now_ms(), 40);
    }
}
