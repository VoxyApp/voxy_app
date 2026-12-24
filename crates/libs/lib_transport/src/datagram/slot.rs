/// Состояние исходящего потока (одна `Identity`): счётчик пакетов и опорный RTP-таймстамп.
///
/// * `seq` — номер пакета: забота транспорта, растёт на каждый отправленный пакет.
/// * `base_timestamp` — случайное начало шкалы RTP (как в RFC 3550: не раскрывает время старта и
///   защищает от совпадений между потоками). Настоящий таймстамп — `base + позиция в потоке`
///   (см. [`StreamState::timestamp_at`]), где позиция — число отсчётов (на канал), реально
///   прошедших от начала потока.
/// * `auto_*` — запасной режим для данных без явной позиции: таймстамп растёт на фиксированный
///   интервал за каждый пакет. Для аудио с пропусками (DTX, сброс кадров, пропущенные тики) он
///   неточен, поэтому голос отправляется с явной позицией.
#[derive(Debug, Clone)]
pub struct StreamState {
    pub seq: u32,
    base_timestamp: u32,
    auto_timestamp: u32,
    clock_rate: u32,
    packet_interval_ms: u32,
    pub enabled: bool,
}

/// Прежнее имя (состояние раньше ключевалось по слоту).
pub type SlotState = StreamState;

impl StreamState {
    pub fn new(clock_rate: u32, packet_interval_ms: u32) -> Self {
        let base = rand::random::<u32>();
        Self::with_start(clock_rate, packet_interval_ms, rand::random::<u32>(), base)
    }

    /// Детерминированный конструктор (тесты, воспроизводимые прогоны).
    pub fn with_start(
        clock_rate: u32,
        packet_interval_ms: u32,
        seq: u32,
        base_timestamp: u32,
    ) -> Self {
        Self {
            seq,
            base_timestamp,
            auto_timestamp: base_timestamp,
            clock_rate,
            packet_interval_ms,
            enabled: true,
        }
    }

    pub const fn next_sequence(&mut self) -> u32 {
        let seq = self.seq;
        self.seq = self.seq.wrapping_add(1);
        seq
    }

    /// RTP-таймстамп для позиции `position` (отсчётов на канал от начала потока).
    /// Позиция `u64` переносится в `u32` по модулю 2^32, как и положено RTP.
    #[inline]
    pub const fn timestamp_at(&self, position: u64) -> u32 {
        self.base_timestamp.wrapping_add(position as u32)
    }

    /// Запасной режим: таймстамп растёт на интервал пакета за каждый вызов.
    pub const fn next_timestamp(&mut self) -> u32 {
        let samples_per_packet = (self.clock_rate * self.packet_interval_ms) / 1000;
        let ts = self.auto_timestamp;
        self.auto_timestamp = self.auto_timestamp.wrapping_add(samples_per_packet);
        ts
    }

    /// Новый случайный опорный таймстамп (после длинной паузы или перезапуска источника).
    pub fn reset_timestamp(&mut self) {
        self.base_timestamp = rand::random::<u32>();
        self.auto_timestamp = self.base_timestamp;
    }

    pub const fn clock_rate(&self) -> u32 {
        self.clock_rate
    }
}
