use crate::audio::AudioFrame;
use lib_utils::time::{Duration, Instant};
use std::collections::VecDeque;

// ============================================================
// Адаптивный джиттер-буфер без лишних аллокаций
// ============================================================
pub struct JitterBuffer<const FRAME_SIZE: usize> {
    frames: VecDeque<AudioFrame>,

    // Статистика для адаптации
    target_delay_frames: usize, // целевая задержка в фреймах (3 = 60ms)
    min_delay_frames: usize,    // 2 фрейма = 40ms
    max_delay_frames: usize,    // 15 фреймов = 300ms

    // Статистика потерь
    total_received: u64,
    late_losses: u64,
    last_adjustment: Instant,
}

impl<const FRAME_SIZE: usize> JitterBuffer<FRAME_SIZE> {
    pub const fn frame_size(&self) -> usize {
        FRAME_SIZE
    }

    pub fn new() -> Self {
        Self {
            frames: VecDeque::with_capacity(20),
            target_delay_frames: 2, // начинаем с 40ms
            min_delay_frames: 1,    // 20ms минимум
            max_delay_frames: 15,   // 300ms максимум
            total_received: 0,
            late_losses: 0,
            last_adjustment: Instant::now(),
        }
    }

    /// Установить минимальную задержку в фреймах (1 фрейм = 20ms)
    #[inline]
    pub fn set_min_delay(&mut self, frames: usize) {
        self.min_delay_frames = frames.clamp(1, self.max_delay_frames);
        if self.target_delay_frames < self.min_delay_frames {
            self.target_delay_frames = self.min_delay_frames;
        }
    }

    /// Установить целевую задержку в фреймах
    #[inline]
    pub fn set_target_delay(&mut self, frames: usize) {
        self.target_delay_frames = frames.clamp(self.min_delay_frames, self.max_delay_frames);
    }

    /// Плавное изменение целевой задержки (по 1 фрейму за раз)
    /// Это предотвращает резкие скачки задержки
    #[inline]
    pub fn set_target_delay_smooth(&mut self, frames: usize) {
        let clamped = frames.clamp(self.min_delay_frames, self.max_delay_frames);

        if clamped > self.target_delay_frames {
            self.target_delay_frames = (self.target_delay_frames + 1).min(clamped);
        } else if clamped < self.target_delay_frames {
            self.target_delay_frames = (self.target_delay_frames - 1).max(clamped);
        }
    }

    /// Добавить PCM фрейм
    #[inline]
    pub fn push(&mut self, frame: AudioFrame) {
        self.total_received += 1;

        if self.frames.len() >= self.max_delay_frames * 3 {
            self.late_losses += 1;
            return;
        }

        self.frames.push_back(frame);
    }

    /// Получить следующий фрейм с time-stretching
    #[inline]
    pub fn pop(&mut self) -> Option<AudioFrame> {
        if self.frames.len() > self.target_delay_frames {
            self.frames.pop_front()
        } else {
            None
        }
    }

    /// Обновить целевую задержку на основе статистики
    /// Используйте этот метод для быстрой адаптации (резкие изменения)
    #[inline]
    pub fn update_target(&mut self, network_delay_ms: f64, jitter_ms: f64) {
        // Пересчитываем только каждые 500ms для экономии CPU
        if self.last_adjustment.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_adjustment = Instant::now();

        let loss_rate = if self.total_received > 0 {
            self.late_losses as f64 / self.total_received as f64
        } else {
            0.0
        };

        // Адаптивная логика
        if loss_rate > 0.05 {
            // Много потерь - увеличиваем буфер
            self.target_delay_frames = (self.target_delay_frames + 2).min(self.max_delay_frames);
        } else if loss_rate < 0.01 && self.target_delay_frames > self.min_delay_frames {
            // Мало потерь - уменьшаем
            self.target_delay_frames = (self.target_delay_frames - 1).max(self.min_delay_frames);
        }

        // Корректируем на основе сетевых условий
        let optimal = ((network_delay_ms + jitter_ms * 2.0) / 20.0).ceil() as usize;
        self.target_delay_frames = optimal.clamp(self.min_delay_frames, self.max_delay_frames);
    }

    #[inline]
    pub fn target_ms(&self) -> f64 {
        self.target_delay_frames as f64 * 20.0
    }

    #[inline]
    pub fn loss_rate(&self) -> f64 {
        if self.total_received > 0 {
            self.late_losses as f64 / self.total_received as f64 * 100.0
        } else {
            0.0
        }
    }
}

#[allow(unused)]
#[derive(Debug, Clone)]
pub struct NetworkStats {
    // Кольцевой буфер для последних 100 задержек
    delays: [f64; 100],
    delay_idx: usize,
    delay_count: usize,

    // Статистика
    median_delay_ms: f64,
    percentile_95_ms: f64,
    min_delay_ms: f64,
    total_packets: u64,
    lost_packets: u64,
}

#[allow(unused)]
impl NetworkStats {
    pub fn new() -> Self {
        Self {
            delays: [0.0; 100],
            delay_idx: 0,
            delay_count: 0,
            median_delay_ms: 0.0,
            percentile_95_ms: 0.0,
            min_delay_ms: f64::MAX,
            total_packets: 0,
            lost_packets: 0,
        }
    }

    pub fn update(&mut self, delay_ms: f64) {
        // Игнорируем выбросы > 500ms (это уже не RTT)
        if delay_ms < 500.0 {
            self.delays[self.delay_idx] = delay_ms;
            self.delay_idx = (self.delay_idx + 1) % 100;
            if self.delay_count < 100 {
                self.delay_count += 1;
            }

            if delay_ms < self.min_delay_ms {
                self.min_delay_ms = delay_ms;
            }
        } else {
            self.lost_packets += 1;
        }

        self.total_packets += 1;

        // Пересчитываем статистику каждые 50 пакетов
        if self.total_packets % 50 == 0 {
            self.recalculate_stats();
        }
    }

    fn recalculate_stats(&mut self) {
        if self.delay_count == 0 {
            return;
        }

        let mut sorted = [0.0f64; 100];
        sorted[..self.delay_count].copy_from_slice(&self.delays[..self.delay_count]);
        sorted[..self.delay_count].sort_by(|a, b| a.partial_cmp(b).unwrap());

        // Медиана (50-й перцентиль)
        let mid = self.delay_count / 2;
        self.median_delay_ms = sorted[mid];

        // 95-й перцентиль
        let idx_95 = (sorted.len() as f64 * 0.95) as usize;
        self.percentile_95_ms = sorted[idx_95.min(sorted.len() - 1)];

        // Минимум из последних 100 замеров
        self.min_delay_ms = sorted[0];
    }

    pub fn avg_delay_ms(&self) -> f64 {
        self.median_delay_ms
    }

    pub fn jitter_ms(&self) -> f64 {
        (self.percentile_95_ms - self.median_delay_ms).max(0.0)
    }

    pub fn loss_rate(&self) -> f64 {
        if self.total_packets == 0 {
            return 0.0;
        }
        self.lost_packets as f64 / self.total_packets as f64 * 100.0
    }
}
