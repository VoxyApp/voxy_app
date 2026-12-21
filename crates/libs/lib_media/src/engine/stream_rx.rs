//! `StreamRx` — приёмный буфер аудиопотока: переупорядочивание, адаптивная задержка,
//! маскировка потерь и защита от рестарта отправителя.
//!
//! Это детерминированный автомат без сети, времени ОС и кодека: вызывающий подаёт пакеты с
//! временем прихода ([`StreamRx::push`]) и раз в кадр воспроизведения запрашивает событие
//! ([`StreamRx::pop`]). Часы воспроизведения — это сами вызовы `pop`, поэтому буфер **никогда
//! не ждёт потерянного пакета**: пропавший пакет маскируется (`Conceal`), и поток идёт дальше.
//! (Прежний `JitterBuffer` из `lib_transport` двигал `next_expected` только при приходе
//! ровно ожидаемого пакета и после первой потери молчал вечно — дефект C2.)
//!
//! Поведение:
//! * пока буфер не набрал целевую задержку — `Silence` (первичная буферизация);
//! * есть пакет с ожидаемым номером — `Packet`;
//! * пакета нет, но позже уже пришли другие — это потеря: `Conceal`, номер продвигается;
//! * буфер пуст (недолёт) — `Conceal` без продвижения; после [`RxConfig::max_conceal_run`]
//!   подряд — повторная буферизация (`Silence`);
//! * избыток накопленных кадров (дрейф часов, всплеск) сбрасывается по одному за вызов;
//! * целевая задержка адаптируется по оценке джиттера RFC 3550: растёт сразу, убывает медленно;
//! * резкий скачок номеров (рестарт отправителя) — повторная синхронизация.
//!
//! Горячий путь (`push`/`pop`) не аллоцирует: кольцо слотов создаётся в `new`.

/// Настройки приёмного буфера.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RxConfig {
    /// Длительность кадра, мкс (20 мс = 20_000).
    pub frame_us: u64,
    /// Тактовая частота медиа-таймстампов, Гц (аудио — 48_000).
    pub clock_rate: u32,
    /// Ёмкость кольца в пакетах (окно допустимого опережения).
    pub capacity: usize,
    /// Нижняя граница целевой задержки, кадров.
    pub min_delay_frames: u32,
    /// Верхняя граница целевой задержки, кадров.
    pub max_delay_frames: u32,
    /// Начальная целевая задержка, кадров.
    pub initial_delay_frames: u32,
    /// Через сколько подряд маскировок недолёта буфер уходит в повторную буферизацию.
    pub max_conceal_run: u32,
    /// Сколько кадров маскировки (PLC) допустимо перед пропуском разрыва в нумерации:
    /// дольше PLC всё равно звучит тишиной, а задержка при этом копилась бы.
    pub gap_conceal_frames: u32,
    /// Сколько `pop` без пакетов допустимо при первичной буферизации, прежде чем стартовать
    /// с тем, что есть.
    pub max_buffering_ticks: u32,
    /// Сколько последовательных «чужих» пакетов (за окном) считать рестартом отправителя.
    pub resync_streak: u32,
    /// Через сколько `pop` подряд с избытком задержки у цели снижать её на кадр.
    pub shrink_after_ticks: u32,
}

impl Default for RxConfig {
    fn default() -> Self {
        Self {
            frame_us: 20_000,
            clock_rate: 48_000,
            capacity: 64,
            min_delay_frames: 1,
            max_delay_frames: 10,
            initial_delay_frames: 3,
            max_conceal_run: 10,
            gap_conceal_frames: 2,
            max_buffering_ticks: 15,
            resync_streak: 3,
            shrink_after_ticks: 250,
        }
    }
}

/// Событие воспроизведения на один кадр.
#[derive(Debug, PartialEq, Eq)]
pub enum RxEvent<P> {
    /// Штатный пакет — его надо декодировать.
    Packet(P),
    /// Пакета нет: потеря или недолёт — запустить PLC кодека.
    Conceal,
    /// Нечего играть (первичная или повторная буферизация) — тишина.
    Silence,
}

/// Что произошло с пакетом при приёме.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushOutcome {
    Accepted,
    /// Такой номер уже лежит в буфере.
    Duplicate,
    /// Пакет опоздал: его кадр уже проигран или замаскирован.
    Late,
    /// Пакет за пределами окна (скачок номеров); не принят.
    OutOfWindow,
    /// Принят как первый пакет нового потока: прежнее состояние сброшено.
    Resynced,
}

/// Счётчики.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RxStats {
    pub received: u64,
    pub played: u64,
    /// Маскировок из-за потери (гэп с более поздними пакетами).
    pub lost: u64,
    /// Маскировок из-за недолёта (буфер пуст).
    pub underflow: u64,
    pub late: u64,
    pub duplicate: u64,
    pub out_of_window: u64,
    /// Пакеты, брошенные ради ограничения накопленной задержки.
    pub discarded_overflow: u64,
    pub resyncs: u64,
    pub rebuffers: u64,
}

struct Entry<P> {
    seq: u32,
    payload: P,
}

/// Приёмный буфер. `P` — полезная нагрузка пакета (например, `Bytes`).
pub struct StreamRx<P> {
    cfg: RxConfig,
    slots: Vec<Option<Entry<P>>>,
    /// Номер кадра, который будет проигран следующим.
    next_seq: u32,
    /// Есть ли опорный номер (получен хотя бы один пакет).
    has_base: bool,
    started: bool,
    /// Поток уже хоть раз выдавал кадры: `next_seq` нельзя сдвигать назад (иначе запоздавший
    /// дубликат проигранного пакета был бы воспроизведён повторно).
    has_output: bool,
    buffered: usize,
    buffering_ticks: u32,
    conceal_run: u32,
    target_frames: u32,
    shrink_ticks: u32,
    // Оценка джиттера (RFC 3550), мкс.
    jitter_us: f64,
    prev: Option<(u32, u32, u64)>, // (seq, ts, arrival_us)
    // Детектор рестарта.
    foreign_last: Option<u32>,
    foreign_streak: u32,
    stats: RxStats,
}

#[inline]
fn seq_diff(a: u32, b: u32) -> i32 {
    a.wrapping_sub(b) as i32
}

impl<P> StreamRx<P> {
    pub fn new(cfg: RxConfig) -> Self {
        let capacity = cfg.capacity.max(8);
        let target = cfg
            .initial_delay_frames
            .clamp(cfg.min_delay_frames.max(1), cfg.max_delay_frames.max(1));
        Self {
            cfg: RxConfig { capacity, ..cfg },
            slots: (0..capacity).map(|_| None).collect(),
            next_seq: 0,
            has_base: false,
            started: false,
            has_output: false,
            buffered: 0,
            buffering_ticks: 0,
            conceal_run: 0,
            target_frames: target,
            shrink_ticks: 0,
            jitter_us: 0.0,
            prev: None,
            foreign_last: None,
            foreign_streak: 0,
            stats: RxStats::default(),
        }
    }

    #[inline]
    fn index(&self, seq: u32) -> usize {
        (seq as usize) % self.slots.len()
    }

    /// Принимает пакет. `arrival_us` — монотонное время прихода, мкс; `ts` — медиа-таймстамп.
    pub fn push(&mut self, seq: u32, ts: u32, arrival_us: u64, payload: P) -> PushOutcome {
        self.stats.received += 1;
        let cap = self.slots.len() as i32;

        if !self.has_base {
            self.has_base = true;
            self.next_seq = seq;
        }

        let diff = seq_diff(seq, self.next_seq);

        // До старта разрешаем пакетам «обогнать» первый (переупорядочивание на входе).
        if !self.started && !self.has_output && diff < 0 && diff > -cap {
            self.next_seq = seq;
        }
        let diff = seq_diff(seq, self.next_seq);

        if diff < 0 {
            if self.is_foreign(seq, diff) {
                return self.resync(seq, ts, arrival_us, payload);
            }
            self.stats.late += 1;
            return PushOutcome::Late;
        }
        if diff >= cap {
            if self.is_foreign(seq, diff) {
                return self.resync(seq, ts, arrival_us, payload);
            }
            self.stats.out_of_window += 1;
            return PushOutcome::OutOfWindow;
        }
        self.foreign_streak = 0;
        self.foreign_last = None;

        let idx = self.index(seq);
        if self.slots[idx].as_ref().is_some_and(|e| e.seq == seq) {
            self.stats.duplicate += 1;
            return PushOutcome::Duplicate;
        }
        self.slots[idx] = Some(Entry { seq, payload });
        self.buffered += 1;
        self.update_jitter(seq, ts, arrival_us);
        PushOutcome::Accepted
    }

    /// Пакет вне окна считается рестартом отправителя, если подряд пришло несколько
    /// пакетов с последовательными номерами.
    fn is_foreign(&mut self, seq: u32, _diff: i32) -> bool {
        match self.foreign_last {
            Some(last) if seq == last.wrapping_add(1) => self.foreign_streak += 1,
            _ => self.foreign_streak = 1,
        }
        self.foreign_last = Some(seq);
        self.foreign_streak >= self.cfg.resync_streak
    }

    fn resync(&mut self, seq: u32, ts: u32, arrival_us: u64, payload: P) -> PushOutcome {
        for s in &mut self.slots {
            *s = None;
        }
        self.buffered = 0;
        self.next_seq = seq;
        self.started = false;
        self.has_output = false;
        self.buffering_ticks = 0;
        self.conceal_run = 0;
        self.prev = None;
        self.foreign_last = None;
        self.foreign_streak = 0;
        self.stats.resyncs += 1;
        let idx = self.index(seq);
        self.slots[idx] = Some(Entry { seq, payload });
        self.buffered = 1;
        self.update_jitter(seq, ts, arrival_us);
        PushOutcome::Resynced
    }

    /// Оценка джиттера по RFC 3550: `J += (|D| - J) / 16`.
    fn update_jitter(&mut self, seq: u32, ts: u32, arrival_us: u64) {
        if let Some((pseq, pts, parr)) = self.prev
            && seq_diff(seq, pseq) > 0
        {
            let d_arr = arrival_us as i64 - parr as i64;
            let d_ts =
                ts.wrapping_sub(pts) as i32 as i64 * 1_000_000 / i64::from(self.cfg.clock_rate);
            let d = (d_arr - d_ts).unsigned_abs() as f64;
            self.jitter_us += (d - self.jitter_us) / 16.0;
        }
        if self.prev.is_none_or(|(pseq, _, _)| seq_diff(seq, pseq) > 0) {
            self.prev = Some((seq, ts, arrival_us));
        }
        self.adapt_target();
    }

    /// Целевая задержка: один кадр на упаковку плюс запас на три средних джиттера.
    fn adapt_target(&mut self) {
        let need_us = self.cfg.frame_us as f64 + 3.0 * self.jitter_us;
        let desired = ((need_us / self.cfg.frame_us as f64).ceil() as u32).clamp(
            self.cfg.min_delay_frames.max(1),
            self.cfg.max_delay_frames.max(1),
        );
        if desired > self.target_frames {
            self.target_frames = desired; // растёт сразу
            self.shrink_ticks = 0;
        }
    }

    /// Возвращает событие для очередного кадра воспроизведения. Вызывается строго раз в кадр.
    pub fn pop(&mut self) -> RxEvent<P> {
        if !self.started {
            if !self.has_base || self.buffered == 0 {
                return RxEvent::Silence;
            }
            self.buffering_ticks += 1;
            if (self.buffered as u32) < self.target_frames
                && self.buffering_ticks < self.cfg.max_buffering_ticks
            {
                return RxEvent::Silence;
            }
            self.started = true;
            self.has_output = true;
            self.conceal_run = 0;
            // Старт с самого раннего принятого номера, а не с «первого пришедшего».
            self.align_to_earliest();
        }

        self.shed_excess();

        let idx = self.index(self.next_seq);
        if self.slots[idx]
            .as_ref()
            .is_some_and(|e| e.seq == self.next_seq)
            && let Some(entry) = self.slots[idx].take()
        {
            self.buffered -= 1;
            self.next_seq = self.next_seq.wrapping_add(1);
            self.conceal_run = 0;
            self.stats.played += 1;
            self.maybe_shrink();
            return RxEvent::Packet(entry.payload);
        }

        if self.buffered > 0 {
            // Потеря: позже уже есть пакеты. Кадр маскируем и идём дальше (закрытие C2).
            // Длинный разрыв пропускаем скачком, оставляя `gap_conceal_frames` кадров PLC.
            let ahead = self.distance_to_earliest();
            let keep = self.cfg.gap_conceal_frames.max(1);
            if ahead > keep {
                let skip = ahead - keep;
                self.next_seq = self.next_seq.wrapping_add(skip);
                self.stats.lost += u64::from(skip);
            }
            self.next_seq = self.next_seq.wrapping_add(1);
            self.stats.lost += 1;
            self.conceal_run += 1;
            return RxEvent::Conceal;
        }

        // Недолёт: буфер пуст. Номер не продвигаем — ждём именно его, но не вечно.
        self.stats.underflow += 1;
        self.conceal_run += 1;
        if self.conceal_run > self.cfg.max_conceal_run {
            self.started = false;
            self.buffering_ticks = 0;
            self.conceal_run = 0;
            self.stats.rebuffers += 1;
            return RxEvent::Silence;
        }
        RxEvent::Conceal
    }

    /// Сколько номеров от `next_seq` до ближайшего присутствующего пакета (0, если не найден).
    fn distance_to_earliest(&self) -> u32 {
        let mut best: Option<u32> = None;
        for e in self.slots.iter().flatten() {
            let d = seq_diff(e.seq, self.next_seq);
            if d >= 0 {
                best = Some(best.map_or(d as u32, |b| b.min(d as u32)));
            }
        }
        best.unwrap_or(0)
    }

    /// Ставит `next_seq` на самый ранний пакет в буфере (вдруг пришедший позже, но старше).
    fn align_to_earliest(&mut self) {
        let mut best: Option<u32> = None;
        for e in self.slots.iter().flatten() {
            best = Some(match best {
                Some(b) if seq_diff(e.seq, b) >= 0 => b,
                _ => e.seq,
            });
        }
        if let Some(b) = best {
            // Номера, пропущенные за время повторной буферизации, — потерянные.
            let gap = seq_diff(b, self.next_seq);
            if self.stats.played > 0 && gap > 0 {
                self.stats.lost += gap as u64;
            }
            self.next_seq = b;
        }
    }

    /// Сбрасывает по одному самому старому пакету, пока задержка превышает цель + 2 кадра.
    fn shed_excess(&mut self) {
        if (self.buffered as u32) > self.target_frames + 2 {
            // Ищем первый присутствующий пакет начиная с next_seq и пропускаем его.
            for _ in 0..self.slots.len() {
                let idx = self.index(self.next_seq);
                let present = self.slots[idx]
                    .as_ref()
                    .is_some_and(|e| e.seq == self.next_seq);
                self.next_seq = self.next_seq.wrapping_add(1);
                if present {
                    self.slots[idx] = None;
                    self.buffered -= 1;
                    self.stats.discarded_overflow += 1;
                    break;
                } else {
                    self.stats.lost += 1;
                }
            }
        }
    }

    /// Целевая задержка убывает медленно, только если запас долго не использовался.
    fn maybe_shrink(&mut self) {
        let need_us = self.cfg.frame_us as f64 + 3.0 * self.jitter_us;
        let desired = ((need_us / self.cfg.frame_us as f64).ceil() as u32).clamp(
            self.cfg.min_delay_frames.max(1),
            self.cfg.max_delay_frames.max(1),
        );
        if desired < self.target_frames {
            self.shrink_ticks += 1;
            if self.shrink_ticks >= self.cfg.shrink_after_ticks {
                self.target_frames -= 1;
                self.shrink_ticks = 0;
            }
        } else {
            self.shrink_ticks = 0;
        }
    }

    /// Сколько пакетов сейчас лежит в буфере.
    #[inline]
    pub fn buffered_frames(&self) -> usize {
        self.buffered
    }

    /// Текущая целевая задержка, кадров.
    #[inline]
    pub fn target_delay_frames(&self) -> u32 {
        self.target_frames
    }

    /// Оценка джиттера, мкс.
    #[inline]
    pub fn jitter_us(&self) -> f64 {
        self.jitter_us
    }

    #[inline]
    pub fn stats(&self) -> RxStats {
        self.stats
    }

    /// Идёт ли воспроизведение (после первичной буферизации).
    #[inline]
    pub fn is_started(&self) -> bool {
        self.started
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_utils::{alloc::tracker::measure_allocs, test::target_test};

    #[target_test]
    fn recovers_after_single_packet_loss_c2() {
        let mut rx = StreamRx::new(RxConfig {
            initial_delay_frames: 2,
            ..RxConfig::default()
        });

        assert_eq!(rx.push(0, 0, 0, 0u32), PushOutcome::Accepted);
        assert_eq!(rx.push(1, 960, 20_000, 1), PushOutcome::Accepted);
        // 2 потерян
        assert_eq!(rx.push(3, 2_880, 60_000, 3), PushOutcome::Accepted);
        assert_eq!(rx.push(4, 3_840, 80_000, 4), PushOutcome::Accepted);

        assert_eq!(rx.pop(), RxEvent::Packet(0));
        assert_eq!(rx.pop(), RxEvent::Packet(1));
        assert_eq!(rx.pop(), RxEvent::Conceal); // 2 потерян
        assert_eq!(rx.pop(), RxEvent::Packet(3));
        assert_eq!(rx.pop(), RxEvent::Packet(4));

        let st = rx.stats();
        assert_eq!(st.played, 4);
        assert_eq!(st.lost, 1);
    }

    #[target_test]
    fn reorders_out_of_order_packets() {
        let mut rx = StreamRx::new(RxConfig {
            initial_delay_frames: 3,
            ..RxConfig::default()
        });

        assert_eq!(rx.push(0, 0, 0, 0u32), PushOutcome::Accepted);
        assert_eq!(rx.push(2, 1_920, 40_000, 2), PushOutcome::Accepted);
        assert_eq!(rx.push(1, 960, 20_000, 1), PushOutcome::Accepted);
        assert_eq!(rx.push(3, 2_880, 60_000, 3), PushOutcome::Accepted);

        assert_eq!(rx.pop(), RxEvent::Packet(0));
        assert_eq!(rx.pop(), RxEvent::Packet(1));
        assert_eq!(rx.pop(), RxEvent::Packet(2));
        assert_eq!(rx.pop(), RxEvent::Packet(3));
    }

    #[target_test]
    fn skips_long_gap_keeping_gap_conceal_frames() {
        let mut rx = StreamRx::new(RxConfig {
            initial_delay_frames: 2,
            gap_conceal_frames: 2,
            ..RxConfig::default()
        });

        assert_eq!(rx.push(0, 0, 0, 0u32), PushOutcome::Accepted);
        // Разрыв 1..=11 (11 потерянных кадров)
        assert_eq!(rx.push(12, 12 * 960, 240_000, 12), PushOutcome::Accepted);
        assert_eq!(rx.push(13, 13 * 960, 260_000, 13), PushOutcome::Accepted);

        assert_eq!(rx.pop(), RxEvent::Packet(0));
        // Должно быть ровно 2 Conceal, затем сразу пакет 12
        assert_eq!(rx.pop(), RxEvent::Conceal);
        assert_eq!(rx.pop(), RxEvent::Conceal);
        assert_eq!(rx.pop(), RxEvent::Packet(12));
        assert_eq!(rx.pop(), RxEvent::Packet(13));
        assert_eq!(rx.stats().lost, 11);
    }

    #[target_test]
    fn resyncs_on_sender_restart() {
        let mut rx = StreamRx::new(RxConfig {
            initial_delay_frames: 2,
            resync_streak: 3,
            ..RxConfig::default()
        });

        assert_eq!(rx.push(100, 0, 0, 100u32), PushOutcome::Accepted);
        assert_eq!(rx.push(101, 960, 20_000, 101), PushOutcome::Accepted);
        assert_eq!(rx.pop(), RxEvent::Packet(100));

        // Рестарт отправителя с seq = 0
        assert_eq!(rx.push(0, 0, 40_000, 0), PushOutcome::Late);
        assert_eq!(rx.push(1, 960, 60_000, 1), PushOutcome::Late);
        assert_eq!(rx.push(2, 1_920, 80_000, 2), PushOutcome::Resynced);
        assert_eq!(rx.stats().resyncs, 1);
    }

    #[target_test]
    fn push_pop_steady_state_zero_allocs() {
        let mut rx = StreamRx::new(RxConfig {
            initial_delay_frames: 2,
            ..RxConfig::default()
        });

        // Прогрев
        for i in 0..4u32 {
            rx.push(i, i * 960, u64::from(i) * 20_000, i);
        }
        let _ = rx.pop();
        let _ = rx.pop();

        let (count, bytes) = measure_allocs(|| {
            for i in 4..1_004u32 {
                rx.push(i, i * 960, u64::from(i) * 20_000, i);
                let _ = rx.pop();
            }
        });
        assert_eq!((count, bytes), (0, 0));
    }

    #[target_test]
    fn long_500ms_pause_retriggers_rebuffering_and_recovers() {
        let mut rx = StreamRx::new(RxConfig {
            initial_delay_frames: 2,
            max_conceal_run: 10, // 200 мс до ребуферинга
            ..RxConfig::default()
        });

        // Короткий старт: 2 кадра
        assert_eq!(rx.push(0, 0, 0, 0u32), PushOutcome::Accepted);
        assert_eq!(rx.push(1, 960, 20_000, 1), PushOutcome::Accepted);
        assert_eq!(rx.pop(), RxEvent::Packet(0));
        assert_eq!(rx.pop(), RxEvent::Packet(1));

        // Пауза 500 мс = 25 тиков по 20 мс без пакетов.
        // Первые 10 тиков — Conceal (недолёт), 11-й — уход в ребуферинг (Silence),
        // оставшиеся 14 — Silence, пока буфер пуст.
        for i in 0..25u32 {
            let ev = rx.pop();
            if i < 10 {
                assert_eq!(ev, RxEvent::Conceal, "tick {i} should conceal");
            } else {
                assert_eq!(ev, RxEvent::Silence, "tick {i} should be silence");
            }
        }
        assert!(!rx.is_started());
        assert_eq!(rx.stats().rebuffers, 1);
        assert_eq!(rx.stats().underflow, 11);

        // Поток возобновляется с кадра 27 (25 кадров пропущено за время паузы).
        assert_eq!(rx.push(27, 27 * 960, 540_000, 27), PushOutcome::Accepted);
        assert_eq!(rx.push(28, 28 * 960, 560_000, 28), PushOutcome::Accepted);

        assert_eq!(rx.pop(), RxEvent::Packet(27));
        assert_eq!(rx.pop(), RxEvent::Packet(28));
        assert!(rx.is_started());
        assert_eq!(rx.stats().played, 4);
        assert_eq!(rx.stats().lost, 25);
    }
}
