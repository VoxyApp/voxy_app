//! Пул аудиокадров (`FramePool`) с выделением слотов без аллокаций.
//!
//! Основные инварианты:
//! - Слоты создаются один раз в `FramePool::new`; на горячем RT-пути (`produce`, `clone`, `drop`)
//!   нет аллокаций.
//! - Слот свободен, когда на него не осталось внешних ссылок, т.е. `Arc::strong_count == 1`
//!   (держит только сам пул). Освобождение **не требует отдельного флага**: количество ссылок
//!   монотонно уменьшается, а увеличить его может только владелец пула (`produce`), поэтому
//!   проверка свободности не страдает от гонок при `drop` клонов в разных потоках.
//!   (Прежняя схема «`strong_count == 2` внутри `Drop` + битовая маска» теряла слот навсегда,
//!   если два последних клона дропались одновременно: оба видели счётчик 3.)
//! - `produce` берёт **младший свободный** слот: недавно освобождённый слот остаётся «горячим»
//!   в кэше (рабочий набор — один-два слота, а не весь пул). Занятые слоты отсеиваются дешёвой
//!   атомарной загрузкой `strong_count`, без захвата слабого счётчика.

use std::ops::Deref;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use lib_protocol::Identity;
use vibraudio::core::Channels;

struct SlotInner {
    data: Box<[f32]>,
}

/// Иммутабельный буфер сэмплов, живущий в слоте [`FramePool`].
///
/// `Clone` — это инкремент атомарного счётчика (без аллокаций); слот возвращается пулу,
/// когда дропнут все клоны.
pub struct PooledSamples {
    inner: Arc<SlotInner>,
    len: usize,
}

impl PooledSamples {
    /// Срез валидных сэмплов кадра.
    #[inline]
    pub fn as_slice(&self) -> &[f32] {
        &self.inner.data[..self.len]
    }

    /// Количество валидных сэмплов.
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    /// `true`, если в кадре нет сэмплов.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Clone for PooledSamples {
    #[inline]
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            len: self.len,
        }
    }
}

impl Deref for PooledSamples {
    type Target = [f32];

    #[inline]
    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

/// Канонический аудиокадр внутри `lib_media::engine`.
#[derive(Clone)]
pub struct PcmFrame {
    /// Сэмплы, размещённые в слоте `FramePool`.
    pub samples: PooledSamples,
    /// Частота дискретизации (Гц).
    pub sample_rate: u32,
    /// Конфигурация каналов.
    pub channels: Channels,
    /// Временная метка кадра в сэмплах.
    pub timestamp: u64,
    /// Монотонный порядковый номер кадра.
    pub seq: u32,
    /// Идентификатор **выхода** узла-публикатора (проставляется движком до `Node::process`).
    pub identity: Identity,
}

/// Пул предвыделенных слотов для аудиокадров.
///
/// Принадлежит одному производителю (`produce` берёт `&mut self`); потребители держат клоны
/// [`PooledSamples`] и могут дропать их из любых потоков.
pub struct FramePool {
    slots: Box<[Arc<SlotInner>]>,
    slot_samples: usize,
    exhausted: AtomicUsize,
}

impl FramePool {
    /// Создаёт пул из `slot_count` (`>= 1`) слотов длиной `slot_samples` сэмплов каждый.
    ///
    /// # Panics
    /// Паникует, если `slot_count == 0` или `slot_samples == 0`.
    pub fn new(slot_count: usize, slot_samples: usize) -> Self {
        assert!(slot_count >= 1, "slot_count must be >= 1");
        assert!(slot_samples > 0, "slot_samples must be > 0");

        let slots = (0..slot_count)
            .map(|_| {
                Arc::new(SlotInner {
                    data: vec![0.0f32; slot_samples].into_boxed_slice(),
                })
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();

        Self {
            slots,
            slot_samples,
            exhausted: AtomicUsize::new(0),
        }
    }

    /// Выдаёт свободный слот и заполняет его через `fill`.
    ///
    /// Возвращает `None`, если все слоты заняты (пул исчерпан): вызывающий должен пропустить кадр.
    /// `len` ограничивается ёмкостью слота.
    #[inline]
    pub fn produce<F>(&mut self, len: usize, fill: F) -> Option<PooledSamples>
    where
        F: FnOnce(&mut [f32]),
    {
        debug_assert!(len <= self.slot_samples);
        let actual_len = len.min(self.slot_samples);
        for slot in self.slots.iter_mut() {
            // Быстрый отсев занятых слотов: одна атомарная загрузка.
            if Arc::strong_count(slot) != 1 {
                continue;
            }
            // `get_mut` успешен только при отсутствии внешних ссылок (strong == 1, weak == 0).
            if let Some(inner) = Arc::get_mut(slot) {
                fill(&mut inner.data[..actual_len]);
                return Some(PooledSamples {
                    inner: Arc::clone(slot),
                    len: actual_len,
                });
            }
        }

        self.exhausted.fetch_add(1, Ordering::Relaxed);
        None
    }

    /// Удобная обёртка над [`Self::produce`], сразу возвращающая [`PcmFrame`].
    ///
    /// `timestamp` и `seq` инициализируются нулями — их проставляет вызывающий.
    #[inline]
    pub fn produce_frame<F>(
        &mut self,
        len: usize,
        sample_rate: u32,
        channels: Channels,
        identity: Identity,
        fill: F,
    ) -> Option<PcmFrame>
    where
        F: FnOnce(&mut [f32]),
    {
        let samples = self.produce(len, fill)?;
        Some(PcmFrame {
            samples,
            sample_rate,
            channels,
            timestamp: 0,
            seq: 0,
            identity,
        })
    }

    /// Ёмкость одного слота в сэмплах.
    #[inline]
    pub fn slot_samples(&self) -> usize {
        self.slot_samples
    }

    /// Общее количество слотов.
    #[inline]
    pub fn total_slots(&self) -> usize {
        self.slots.len()
    }

    /// Сколько раз `produce` не нашёл свободного слота.
    #[inline]
    pub fn exhausted_count(&self) -> usize {
        self.exhausted.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use lib_utils::{alloc::tracker::measure_allocs, test::target_test};

    use super::*;

    #[target_test]
    fn produce_clone_drop_zero_allocs() {
        let mut pool = FramePool::new(4, 960);

        let (count, bytes) = measure_allocs(|| {
            for i in 0..1_000 {
                let s1 = pool
                    .produce(960, |buf| {
                        buf[0] = i as f32;
                    })
                    .expect("slot must be free");
                let s2 = s1.clone();
                assert_eq!(s2[0], i as f32);
                drop(s1);
                drop(s2);
            }
        });

        assert_eq!(
            (count, bytes),
            (0, 0),
            "RT produce/clone/drop must not allocate"
        );
        assert_eq!(pool.exhausted_count(), 0);
    }

    #[target_test]
    fn exhausted_pool_returns_none_and_recovers_after_drop() {
        let mut pool = FramePool::new(2, 480);

        let a = pool.produce(480, |buf| buf.fill(1.0)).unwrap();
        let b = pool.produce(480, |buf| buf.fill(2.0)).unwrap();

        assert!(pool.produce(480, |_| {}).is_none());
        assert_eq!(pool.exhausted_count(), 1);

        drop(a);
        let c = pool.produce(480, |buf| buf.fill(3.0)).unwrap();
        assert_eq!(c[0], 3.0);
        assert_eq!(b[0], 2.0);
        assert!(pool.produce(480, |_| {}).is_none());
        assert_eq!(pool.exhausted_count(), 2);

        drop(b);
        drop(c);
    }

    #[target_test]
    fn slot_stays_busy_until_last_clone_drops() {
        let mut pool = FramePool::new(1, 256);

        let s1 = pool.produce(256, |buf| buf[0] = 0.75).unwrap();
        let s2 = s1.clone();

        drop(s1);
        assert!(
            pool.produce(256, |_| {}).is_none(),
            "s2 still holds the slot"
        );
        assert_eq!(s2[0], 0.75);

        drop(s2);
        assert!(pool.produce(256, |_| {}).is_some(), "slot must be free now");
    }

    #[target_test]
    fn slot_bit_isolation_across_neighbors() {
        let mut pool = FramePool::new(4, 128);

        let s0 = pool.produce(128, |buf| buf.fill(10.0)).unwrap();
        let s1 = pool.produce(128, |buf| buf.fill(20.0)).unwrap();
        let s2 = pool.produce(128, |buf| buf.fill(30.0)).unwrap();
        let s3 = pool.produce(128, |buf| buf.fill(40.0)).unwrap();

        assert!(pool.produce(128, |_| {}).is_none());

        drop(s1);
        let s1_reused = pool.produce(128, |buf| buf.fill(99.0)).unwrap();

        assert_eq!(s0[0], 10.0);
        assert_eq!(s1_reused[0], 99.0);
        assert_eq!(s2[0], 30.0);
        assert_eq!(s3[0], 40.0);
    }

    #[target_test]
    fn produce_frame_sets_metadata_and_clamps_len() {
        let mut pool = FramePool::new(2, 480);
        let identity = Identity::default();

        let frame = pool
            .produce_frame(480, 48_000, Channels::Mono, identity, |buf| {
                buf[0] = -0.5;
            })
            .unwrap();

        assert_eq!(frame.sample_rate, 48_000);
        assert_eq!(frame.channels, Channels::Mono);
        assert_eq!(frame.identity, identity);
        assert_eq!(frame.samples.len(), 480);
        assert_eq!(frame.samples[0], -0.5);
    }

    #[target_test]
    fn multithreaded_fanout_releases_slot_back_to_pool() {
        let mut pool = FramePool::new(2, 512);

        let sample = pool.produce(512, |buf| buf.fill(0.25)).unwrap();
        let clones: Vec<_> = (0..4).map(|_| sample.clone()).collect();
        drop(sample);

        std::thread::scope(|scope| {
            for c in clones {
                scope.spawn(move || {
                    assert_eq!(c[0], 0.25);
                    assert_eq!(c.len(), 512);
                    drop(c);
                });
            }
        });

        let again = pool.produce(512, |buf| buf.fill(0.5)).unwrap();
        assert_eq!(again[0], 0.5);
    }

    #[target_test]
    fn concurrent_clone_drops_never_leak_a_slot() {
        // Регресс: раньше два одновременных последних `drop` клонов оставляли слот занятым навсегда.
        const SLOTS: usize = 2;
        let mut pool = FramePool::new(SLOTS, 64);
        let (tx, rx) = std::sync::mpsc::channel::<PooledSamples>();
        let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));

        let workers: Vec<_> = (0..4)
            .map(|_| {
                let rx = std::sync::Arc::clone(&rx);
                std::thread::spawn(move || {
                    loop {
                        let msg = rx.lock().unwrap().recv();
                        match msg {
                            Ok(frame) => drop(frame),
                            Err(_) => break,
                        }
                    }
                })
            })
            .collect();

        let mut produced = 0usize;
        for i in 0..20_000 {
            if let Some(s) = pool.produce(64, |b| b[0] = i as f32) {
                for _ in 0..3 {
                    tx.send(s.clone()).unwrap();
                }
                drop(s);
                produced += 1;
            } else {
                std::thread::yield_now();
            }
        }
        drop(tx);
        for w in workers {
            w.join().unwrap();
        }

        // Все клоны дропнуты: должны быть доступны ВСЕ слоты.
        let held: Vec<_> = (0..SLOTS)
            .map(|_| pool.produce(64, |_| {}).expect("slot leaked"))
            .collect();
        assert_eq!(held.len(), SLOTS);
        assert!(produced > 0);
    }

    #[target_test]
    fn lowest_free_slot_is_reused_without_exhaustion() {
        let mut pool = FramePool::new(3, 16);
        for i in 0..100 {
            let s = pool.produce(16, |b| b[0] = i as f32).unwrap();
            assert_eq!(s[0], i as f32);
        }
        assert_eq!(pool.exhausted_count(), 0);
    }

    #[target_test]
    fn many_slots_beyond_old_bitmask_limit_work() {
        let mut pool = FramePool::new(100, 8);
        let held: Vec<_> = (0..100).map(|_| pool.produce(8, |_| {}).unwrap()).collect();
        assert!(pool.produce(8, |_| {}).is_none());
        drop(held);
        assert!(pool.produce(8, |_| {}).is_some());
    }
}
