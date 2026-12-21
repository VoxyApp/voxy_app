//! Ограниченная lock-free SPSC-очередь для передачи данных между control- и RT-потоками.
//!
//! Контракт «один производитель — один потребитель» обеспечен типами: `Tx` и `Rx` не
//! клонируются, а их методы берут `&mut self`. На горячем пути нет аллокаций и блокировок.

use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Ring<T> {
    buf: Box<[UnsafeCell<MaybeUninit<T>>]>,
    mask: usize,
    head: AtomicUsize, // индекс следующей записи (producer)
    tail: AtomicUsize, // индекс следующего чтения (consumer)
}

// SAFETY: слоты разделены протоколом head/tail (Release/Acquire): producer пишет только в
// свободные, consumer читает только в занятые; `Tx`/`Rx` уникальны.
unsafe impl<T: Send> Send for Ring<T> {}
unsafe impl<T: Send> Sync for Ring<T> {}

impl<T> Ring<T> {
    fn new(capacity: usize) -> Self {
        let cap = capacity.max(2).next_power_of_two();
        let buf = (0..cap)
            .map(|_| UnsafeCell::new(MaybeUninit::uninit()))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            buf,
            mask: cap - 1,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }
}

impl<T> Drop for Ring<T> {
    fn drop(&mut self) {
        let mut tail = *self.tail.get_mut();
        let head = *self.head.get_mut();
        while tail != head {
            // SAFETY: слоты [tail, head) инициализированы и ещё не прочитаны.
            unsafe { (*self.buf[tail & self.mask].get()).assume_init_drop() };
            tail = tail.wrapping_add(1);
        }
    }
}

/// Передающая сторона очереди.
pub struct Tx<T> {
    ring: Arc<Ring<T>>,
}

/// Принимающая сторона очереди.
pub struct Rx<T> {
    ring: Arc<Ring<T>>,
}

/// Создаёт очередь; ёмкость округляется вверх до степени двойки (минимум 2).
pub fn channel<T>(capacity: usize) -> (Tx<T>, Rx<T>) {
    let ring = Arc::new(Ring::new(capacity));
    (
        Tx {
            ring: Arc::clone(&ring),
        },
        Rx { ring },
    )
}

impl<T> Tx<T> {
    /// Кладёт элемент; при заполненной очереди возвращает его обратно.
    #[inline]
    pub fn try_push(&mut self, item: T) -> Result<(), T> {
        let ring = &*self.ring;
        let head = ring.head.load(Ordering::Relaxed);
        let tail = ring.tail.load(Ordering::Acquire);
        if head.wrapping_sub(tail) > ring.mask {
            return Err(item);
        }
        // SAFETY: слот `head` свободен (проверено выше), его не читает consumer.
        unsafe { (*ring.buf[head & ring.mask].get()).write(item) };
        ring.head.store(head.wrapping_add(1), Ordering::Release);
        Ok(())
    }

    /// Сколько элементов можно положить прямо сейчас (может только вырасти).
    #[inline]
    pub fn free_slots(&self) -> usize {
        let ring = &*self.ring;
        let head = ring.head.load(Ordering::Relaxed);
        let tail = ring.tail.load(Ordering::Acquire);
        ring.mask + 1 - head.wrapping_sub(tail)
    }

    /// Ёмкость очереди.
    #[inline]
    pub fn capacity(&self) -> usize {
        self.ring.mask + 1
    }
}

impl<T> Rx<T> {
    /// Забирает следующий элемент, если он есть.
    #[inline]
    pub fn try_pop(&mut self) -> Option<T> {
        let ring = &*self.ring;
        let tail = ring.tail.load(Ordering::Relaxed);
        let head = ring.head.load(Ordering::Acquire);
        if tail == head {
            return None;
        }
        // SAFETY: слот `tail` опубликован producer'ом (Acquire на head) и ещё не прочитан.
        let item = unsafe { (*ring.buf[tail & ring.mask].get()).assume_init_read() };
        ring.tail.store(tail.wrapping_add(1), Ordering::Release);
        Some(item)
    }
}

#[cfg(test)]
mod tests {
    use lib_utils::test::target_test;

    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[target_test]
    fn push_pop_fifo_and_full_returns_item() {
        let (mut tx, mut rx) = channel::<u32>(4);
        assert_eq!(tx.capacity(), 4);
        for i in 0..4 {
            tx.try_push(i).unwrap();
        }
        assert_eq!(tx.free_slots(), 0);
        assert_eq!(tx.try_push(99), Err(99));
        for i in 0..4 {
            assert_eq!(rx.try_pop(), Some(i));
        }
        assert_eq!(rx.try_pop(), None);
        assert_eq!(tx.free_slots(), 4);
    }

    #[target_test]
    fn wraps_around_many_times() {
        let (mut tx, mut rx) = channel::<usize>(8);
        let (mut w, mut r) = (0usize, 0usize);
        for round in 0..10_000 {
            let n = 1 + round % 5;
            for _ in 0..n {
                if tx.try_push(w).is_ok() {
                    w += 1;
                }
            }
            for _ in 0..(1 + round % 4) {
                if let Some(v) = rx.try_pop() {
                    assert_eq!(v, r);
                    r += 1;
                }
            }
        }
        while let Some(v) = rx.try_pop() {
            assert_eq!(v, r);
            r += 1;
        }
        assert_eq!(r, w);
    }

    #[target_test]
    fn drop_releases_unread_items() {
        static DROPS: AtomicUsize = AtomicUsize::new(0);
        struct D;
        impl Drop for D {
            fn drop(&mut self) {
                DROPS.fetch_add(1, Ordering::SeqCst);
            }
        }
        let (mut tx, rx) = channel::<D>(4);
        tx.try_push(D).ok().unwrap();
        tx.try_push(D).ok().unwrap();
        drop(rx);
        drop(tx);
        assert_eq!(DROPS.load(Ordering::SeqCst), 2);
    }

    #[target_test]
    fn threads_preserve_order() {
        let (mut tx, mut rx) = channel::<u64>(64);
        const N: u64 = 100_000;
        let prod = std::thread::spawn(move || {
            let mut i = 0;
            while i < N {
                if tx.try_push(i).is_ok() {
                    i += 1;
                } else {
                    std::thread::yield_now();
                }
            }
        });
        let mut expect = 0;
        while expect < N {
            match rx.try_pop() {
                Some(v) => {
                    assert_eq!(v, expect);
                    expect += 1;
                }
                None => std::thread::yield_now(),
            }
        }
        prod.join().unwrap();
    }
}
