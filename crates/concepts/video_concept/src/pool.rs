use std::alloc::{Layout, alloc, dealloc, handle_alloc_error};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::consts::ALIGN_BYTES;
use crate::format::VideoFrameMeta;
use crate::types::{ByteLen, SlotIdx};
use crate::utils;

/// Бит 1 = слот свободен, 0 = занят (для 1..=8 слотов; при >8 — AtomicU64).
pub struct FreeSlotMask {
    free: AtomicU8,
}

impl FreeSlotMask {
    pub const MAX_SLOTS: usize = u8::BITS as usize;

    pub const fn new(slot_count: u8) -> Self {
        assert!(slot_count > 0 && (slot_count as usize) <= Self::MAX_SLOTS);
        let init = if (slot_count as usize) == Self::MAX_SLOTS {
            u8::MAX
        } else {
            (1u8 << slot_count) - 1
        };
        Self {
            free: AtomicU8::new(init),
        }
    }

    #[inline(always)]
    pub fn try_acquire(&self) -> Option<SlotIdx> {
        let mut mask = self.free.load(Ordering::Relaxed);
        while mask != 0 {
            let idx = mask.trailing_zeros() as u8;
            let next = mask & (mask - 1);
            match self
                .free
                .compare_exchange_weak(mask, next, Ordering::Acquire, Ordering::Relaxed)
            {
                Ok(_) => return Some(SlotIdx(idx)),
                Err(actual) => mask = actual,
            }
        }
        None
    }

    #[inline(always)]
    pub fn release(&self, idx: SlotIdx) {
        debug_assert!((idx.0 as usize) < Self::MAX_SLOTS);
        let bit = 1u8 << idx.0;
        let prev = self.free.fetch_or(bit, Ordering::Release);
        debug_assert_eq!(prev & bit, 0, "double release into VideoFramePool");
    }
}

struct AlignedBuf {
    ptr: NonNull<u8>,
    layout: Layout,
}

impl AlignedBuf {
    fn new(min_bytes: usize) -> Self {
        assert!(min_bytes > 0, "AlignedBuf size must be > 0");
        let size = utils::align_up_usize(min_bytes, ALIGN_BYTES);
        let layout = Layout::from_size_align(size, ALIGN_BYTES).expect("valid 64B layout");
        // SAFETY: size > 0 и align является степенью двойки (64).
        let raw = unsafe { alloc(layout) };
        let ptr = NonNull::new(raw).unwrap_or_else(|| handle_alloc_error(layout));
        Self { ptr, layout }
    }

    #[inline(always)]
    fn capacity(&self) -> usize {
        self.layout.size()
    }

    #[inline(always)]
    fn as_ptr(&self) -> *const u8 {
        self.ptr.as_ptr()
    }

    /// SAFETY: вызывающий обязан гарантировать отсутствие других ссылок на этот слот.
    #[inline(always)]
    unsafe fn as_slice(&self) -> &[u8] {
        // SAFETY: память валидна, инициализируется перед чтением, размер равен layout.size().
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.layout.size()) }
    }

    /// SAFETY: вызывающий обязан гарантировать эксклюзивный доступ к этому слоту.
    #[allow(clippy::mut_from_ref)] // unsafe fn: эксклюзивность обеспечивает вызывающий
    #[inline(always)]
    unsafe fn as_mut_slice(&self) -> &mut [u8] {
        // SAFETY: вызывающий гарантирует эксклюзивность; память валидна и выровнена по 64 Б.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.layout.size()) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        // SAFETY: ptr был выделен тем же alloc(self.layout) в AlignedBuf::new.
        unsafe { dealloc(self.ptr.as_ptr(), self.layout) };
    }
}

// SAFETY: каждый слот индексируется уникальным токеном из FreeSlotMask,
// поэтому конкурентного мутабельного доступа к одному AlignedBuf не возникает.
unsafe impl Send for AlignedBuf {}
unsafe impl Sync for AlignedBuf {}

pub struct VideoFramePoolInner {
    slots: Box<[AlignedBuf]>,
    free: FreeSlotMask,
    slot_capacity: usize,
}

impl VideoFramePoolInner {
    fn new(slot_count: usize, slot_bytes: usize) -> Self {
        assert!(
            slot_count > 0 && slot_count <= FreeSlotMask::MAX_SLOTS,
            "slot_count must be in 1..={}",
            FreeSlotMask::MAX_SLOTS
        );
        assert!(slot_bytes > 0, "slot_bytes must be > 0");

        let aligned_cap = utils::align_up_usize(slot_bytes, ALIGN_BYTES);
        let mut slots = Vec::with_capacity(slot_count);
        let free = FreeSlotMask::new(slot_count as u8);

        for _ in 0..slot_count {
            slots.push(AlignedBuf::new(aligned_cap));
        }

        // Обнуление один раз при создании пула исключает чтение неинициализированных байт
        // и заранее прогревает (pre-fault) страницы памяти до первого кадра.
        for buf in &slots {
            // SAFETY: на этапе создания все токены ещё внутри пула, эксклюзивность полная.
            unsafe { buf.as_mut_slice().fill(0) };
        }

        Self {
            slots: slots.into_boxed_slice(),
            free,
            slot_capacity: aligned_cap,
        }
    }

    #[inline(always)]
    fn release(&self, idx: SlotIdx) {
        self.free.release(idx);
    }
}

#[derive(Clone)]
pub struct VideoFramePool {
    inner: Arc<VideoFramePoolInner>,
}

impl VideoFramePool {
    pub fn new(slot_count: usize, slot_bytes: usize) -> Self {
        Self {
            inner: Arc::new(VideoFramePoolInner::new(slot_count, slot_bytes)),
        }
    }

    #[inline(always)]
    pub fn slot_capacity(&self) -> usize {
        self.inner.slot_capacity
    }

    /// Возвращает свободный слот без аллокаций; при исчерпании — None.
    #[inline(always)]
    pub fn try_acquire(&self, meta: VideoFrameMeta) -> Option<VideoFrame> {
        let slot_idx = self.inner.free.try_acquire()?;
        Some(VideoFrame {
            meta,
            slot_idx,
            len: ByteLen(0),
            pool: Arc::clone(&self.inner),
        })
    }
}

pub struct VideoFrame {
    pub meta: VideoFrameMeta,
    slot_idx: SlotIdx,
    len: ByteLen,
    pool: Arc<VideoFramePoolInner>,
}

impl VideoFrame {
    #[inline(always)]
    pub fn slot_idx(&self) -> SlotIdx {
        self.slot_idx
    }

    #[inline(always)]
    pub fn len(&self) -> ByteLen {
        self.len
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.len.0 == 0
    }

    #[inline(always)]
    pub fn set_len(&mut self, len: ByteLen) -> bool {
        if len.as_usize() > self.capacity() {
            return false;
        }
        self.len = len;
        true
    }

    #[inline(always)]
    pub fn capacity(&self) -> usize {
        self.pool.slots[self.slot_idx.0 as usize].capacity()
    }

    #[inline(always)]
    pub fn as_ptr(&self) -> *const u8 {
        self.pool.slots[self.slot_idx.0 as usize].as_ptr()
    }

    #[inline(always)]
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: slot_idx принадлежит исключительно этому VideoFrame.
        unsafe { self.pool.slots[self.slot_idx.0 as usize].as_slice() }
    }

    #[inline(always)]
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: &mut self + уникальное владение slot_idx гарантируют отсутствие алиасинга.
        unsafe { self.pool.slots[self.slot_idx.0 as usize].as_mut_slice() }
    }
}

impl Drop for VideoFrame {
    fn drop(&mut self) {
        self.pool.release(self.slot_idx);
    }
}
