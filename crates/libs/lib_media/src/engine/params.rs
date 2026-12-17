//! Неблокирующая SPSC-очередь команд параметров для RT-раннера.
//!
//! Позволяет передавать обновления параметров (`NodeId`, `ParamId`, `f32`)
//! с потока управления/UI на RT-поток без мьютексов и аллокаций на горячем пути.

use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use rustc_hash::FxHashMap;

use super::bus::NodeId;
use super::kind::AudioPcmKind;
use super::node::{Node, ParamId};

/// Команда изменения параметра конкретного узла в RT-графе.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamCmd {
    pub node_id: NodeId,
    pub param_id: ParamId,
    pub value: f32,
}

impl ParamCmd {
    #[inline]
    pub const fn new(node_id: NodeId, param_id: ParamId, value: f32) -> Self {
        Self {
            node_id,
            param_id,
            value,
        }
    }
}

struct SpscRing<T> {
    buf: Box<[UnsafeCell<MaybeUninit<T>>]>,
    mask: usize,
    head: AtomicUsize, // индекс следующей записи (producer)
    tail: AtomicUsize, // индекс следующего чтения (consumer)
}

unsafe impl<T: Send> Send for SpscRing<T> {}
unsafe impl<T: Send> Sync for SpscRing<T> {}

impl<T> SpscRing<T> {
    fn new(capacity: usize) -> Self {
        let cap = capacity.max(2).next_power_of_two();
        let mut vec = Vec::with_capacity(cap);
        for _ in 0..cap {
            vec.push(UnsafeCell::new(MaybeUninit::uninit()));
        }
        Self {
            buf: vec.into_boxed_slice(),
            mask: cap - 1,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    #[inline]
    fn try_push(&self, item: T) -> Result<(), T> {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if head.wrapping_sub(tail) > self.mask {
            return Err(item);
        }

        let idx = head & self.mask;
        unsafe {
            (*self.buf.get_unchecked(idx).get()).write(item);
        }
        self.head.store(head.wrapping_add(1), Ordering::Release);
        Ok(())
    }

    #[inline]
    fn try_pop(&self) -> Option<T> {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if tail == head {
            return None;
        }

        let idx = tail & self.mask;
        let item = unsafe { (*self.buf.get_unchecked(idx).get()).assume_init_read() };
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        Some(item)
    }
}

impl<T> Drop for SpscRing<T> {
    fn drop(&mut self) {
        while self.try_pop().is_some() {}
    }
}

/// Отправитель команд параметров (используется вне RT-потока).
pub struct ParamSender {
    ring: Arc<SpscRing<ParamCmd>>,
}

impl ParamSender {
    /// Пытается положить команду без блокировок и аллокаций.
    #[inline]
    pub fn try_send(&self, cmd: ParamCmd) -> Result<(), ParamCmd> {
        self.ring.try_push(cmd)
    }

    /// Удобный хелпер для отправки пары `(param_id, value)` узлу `node_id`.
    #[inline]
    pub fn try_set(&self, node_id: NodeId, param_id: ParamId, value: f32) -> Result<(), ParamCmd> {
        self.ring.try_push(ParamCmd::new(node_id, param_id, value))
    }
}

/// Приёмник команд параметров (используется на RT-потоке в `AudioRunner`).
pub struct ParamReceiver {
    ring: Arc<SpscRing<ParamCmd>>,
}

impl ParamReceiver {
    /// Применяет все накопившиеся команды к узлам без аллокаций.
    #[inline]
    pub fn drain_into<N: Node<AudioPcmKind>>(&self, nodes: &mut FxHashMap<NodeId, N>) -> usize {
        let mut applied = 0usize;
        while let Some(cmd) = self.ring.try_pop() {
            if let Some(node) = nodes.get_mut(&cmd.node_id) {
                node.set_param(cmd.param_id, cmd.value);
                applied += 1;
            }
        }
        applied
    }
}

/// Создаёт пару `(ParamSender, ParamReceiver)` с предвыделенным буфером.
pub fn param_channel(capacity: usize) -> (ParamSender, ParamReceiver) {
    let ring = Arc::new(SpscRing::new(capacity));
    (
        ParamSender {
            ring: Arc::clone(&ring),
        },
        ParamReceiver { ring },
    )
}
