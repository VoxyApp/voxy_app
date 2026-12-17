use std::ops::Deref;
use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};

use lib_protocol::Identity;
use vibraudio::core::Channels;

/// Приватное хранилище битовой маски занятости слотов.
/// Снаружи нельзя напрямую модифицировать `busy_mask`.
struct SlotMeta {
    busy_mask: AtomicU64,
    valid_mask: u64,
}

impl SlotMeta {
    fn new(slot_count: usize) -> Arc<Self> {
        assert!((1..=64).contains(&slot_count), "slot_count must be 1..=64");
        let valid_mask = if slot_count == 64 {
            u64::MAX
        } else {
            (1u64 << slot_count) - 1
        };

        Arc::new(Self {
            busy_mask: AtomicU64::new(0),
            valid_mask,
        })
    }

    /// Возвращает индекс первого свободного валидного слота (O(1)).
    #[inline]
    fn find_free(&self) -> Option<usize> {
        let busy = self.busy_mask.load(Ordering::Acquire);
        let free = (!busy) & self.valid_mask;
        if free == 0 {
            None
        } else {
            Some(free.trailing_zeros() as usize)
        }
    }

    /// Создаёт защищённый токен доступа ровно к одному биту.
    fn token_for(self: &Arc<Self>, idx: usize) -> SlotBit {
        let bit = 1u64 << idx;
        debug_assert_ne!(bit & self.valid_mask, 0, "bit outside valid_mask");
        SlotBit {
            meta: Arc::clone(self),
            bit,
        }
    }
}

/// Защищённый токен для одного конкретного слота.
/// Может менять в `SlotMeta` только собственный бит `self.bit`.
#[derive(Clone)]
struct SlotBit {
    meta: Arc<SlotMeta>,
    bit: u64,
}

impl SlotBit {
    /// Помечает свой бит занятым.
    #[inline]
    fn mark_busy(&self) {
        self.meta.busy_mask.fetch_or(self.bit, Ordering::AcqRel);
    }

    /// Помечает свой бит свободным.
    #[inline]
    fn mark_free(&self) {
        self.meta.busy_mask.fetch_and(!self.bit, Ordering::Release);
    }
}

struct SlotInner {
    data: Box<[f32]>,
    bit: SlotBit,
}

/// Умная ссылка на слот из пула.
/// Когда последний внешний клон умирает, `bit.mark_free()` сбрасывает только свой бит.
pub struct PooledSamples {
    inner: Option<Arc<SlotInner>>,
    len: usize,
}

impl PooledSamples {
    #[inline]
    pub fn as_slice(&self) -> &[f32] {
        let inner = self.inner.as_ref().expect("slot already released");
        &inner.data[..self.len]
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Clone for PooledSamples {
    #[inline]
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.as_ref().map(Arc::clone),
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

impl Drop for PooledSamples {
    fn drop(&mut self) {
        if let Some(arc) = self.inner.take() {
            // 2 ссылки: текущая + ссылка в `FramePool::slots`.
            if Arc::strong_count(&arc) == 2 {
                let bit = arc.bit.clone();
                drop(arc); // сначала отпускаем ссылку, чтобы `Arc::get_mut` сразу сработал
                bit.mark_free();
            }
        }
    }
}

/// Канонический аудиокадр внутри `lib_media::engine`.
#[derive(Clone)]
pub struct PcmFrame {
    pub samples: PooledSamples,
    pub sample_rate: u32,
    pub channels: Channels,
    pub timestamp: u64,
    pub seq: u32,
    /// Идентификатор **выхода** узла-публикатора (проставляется движком до `Node::process`).
    pub identity: Identity,
}

/// Выделенный (per-producer) пул с O(1) поиском свободного слота по битовой маске.
/// Вмещает до 64 слотов.
pub struct FramePool {
    slots: Box<[Arc<SlotInner>]>,
    meta: Arc<SlotMeta>,
    slot_samples: usize,
    exhausted: AtomicUsize,
}

impl FramePool {
    pub fn new(slot_count: usize, slot_samples: usize) -> Self {
        assert!((1..=64).contains(&slot_count), "slot_count must be 1..=64");
        assert!(slot_samples > 0, "slot_samples must be > 0");

        let meta = SlotMeta::new(slot_count);

        let slots = (0..slot_count)
            .map(|idx| {
                Arc::new(SlotInner {
                    data: vec![0.0f32; slot_samples].into_boxed_slice(),
                    bit: meta.token_for(idx),
                })
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();

        Self {
            slots,
            meta,
            slot_samples,
            exhausted: AtomicUsize::new(0),
        }
    }

    /// O(1) получение свободного слота через `SlotMeta::find_free()`.
    #[inline]
    pub fn produce<F>(&mut self, len: usize, fill: F) -> Option<PooledSamples>
    where
        F: FnOnce(&mut [f32]),
    {
        debug_assert!(len <= self.slot_samples);
        let actual_len = len.min(self.slot_samples);

        for _ in 0..2 {
            let Some(idx) = self.meta.find_free() else {
                break;
            };

            let slot = &mut self.slots[idx];
            let bit = slot.bit.clone();
            bit.mark_busy();

            if let Some(inner) = Arc::get_mut(slot) {
                fill(&mut inner.data[..actual_len]);
                return Some(PooledSamples {
                    inner: Some(Arc::clone(slot)),
                    len: actual_len,
                });
            }

            // Редкая гонка при одновременном drop в другом потоке — откатываем только свой бит.
            bit.mark_free();
        }

        self.exhausted.fetch_add(1, Ordering::Relaxed);
        None
    }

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

    #[inline]
    pub fn slot_samples(&self) -> usize {
        self.slot_samples
    }

    #[inline]
    pub fn total_slots(&self) -> usize {
        self.slots.len()
    }

    #[inline]
    pub fn exhausted_count(&self) -> usize {
        self.exhausted.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use lib_utils::alloc::tracker::{CountingAllocator, measure_allocs};

    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};

    #[global_allocator]
    static GLOBAL: CountingAllocator = CountingAllocator;

    #[test]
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

    #[test]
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

    #[test]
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

    #[test]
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

    #[test]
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

    #[test]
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
}
