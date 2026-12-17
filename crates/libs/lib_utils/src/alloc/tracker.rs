use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering};

pub struct CountingAllocator;

static ALLOC_COUNT: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);

const MAX_DEPTH: usize = 16;
const MAX_SCOPES: usize = 128;

#[derive(Clone, Copy)]
pub struct ScopeStat {
    pub name: &'static str,
    pub count: u32,
    pub bytes: u32,
}

struct ScopeTracker {
    stack: [&'static str; MAX_DEPTH],
    depth: usize,
    entries: [ScopeStat; MAX_SCOPES],
    len: usize,
}

impl ScopeTracker {
    const fn new() -> Self {
        Self {
            stack: [""; MAX_DEPTH],
            depth: 0,
            entries: [ScopeStat {
                name: "",
                count: 0,
                bytes: 0,
            }; MAX_SCOPES],
            len: 0,
        }
    }

    #[inline]
    fn push(&mut self, name: &'static str) {
        if self.depth < MAX_DEPTH {
            self.stack[self.depth] = name;
            self.depth += 1;
        }
    }

    #[inline]
    fn pop(&mut self) {
        if self.depth > 0 {
            self.depth -= 1;
        }
    }

    #[inline]
    fn record(&mut self, size: usize) {
        if self.depth == 0 {
            return;
        }
        // Записываем на самый внутренний (текущий) метод в стеке
        let current = self.stack[self.depth - 1];
        for i in 0..self.len {
            if std::ptr::eq(self.entries[i].name, current) || self.entries[i].name == current {
                self.entries[i].count += 1;
                self.entries[i].bytes = self.entries[i].bytes.saturating_add(size as u32);
                return;
            }
        }
        if self.len < MAX_SCOPES {
            self.entries[self.len] = ScopeStat {
                name: current,
                count: 1,
                bytes: size as u32,
            };
            self.len += 1;
        }
    }

    fn take_top_sorted(&mut self, out: &mut [ScopeStat]) -> usize {
        // Сортировка вставками по убыванию count без аллокаций
        for i in 1..self.len {
            let mut j = i;
            while j > 0 && self.entries[j].count > self.entries[j - 1].count {
                self.entries.swap(j, j - 1);
                j -= 1;
            }
        }
        let n = self.len.min(out.len());
        out[..n].copy_from_slice(&self.entries[..n]);
        self.len = 0;
        n
    }
}

thread_local! {
    static THREAD_ALLOC_COUNT: Cell<u64> = const { Cell::new(0) };
    static THREAD_ALLOC_BYTES: Cell<u64> = const { Cell::new(0) };
    static SCOPES: RefCell<ScopeTracker> = const { RefCell::new(ScopeTracker::new()) };
}

pub struct ScopeGuard;

impl Drop for ScopeGuard {
    #[inline]
    fn drop(&mut self) {
        let _ = SCOPES.try_with(|s| {
            if let Ok(mut tracker) = s.try_borrow_mut() {
                tracker.pop();
            }
        });
    }
}

#[inline]
pub fn enter_scope(name: &'static str) -> ScopeGuard {
    let _ = SCOPES.try_with(|s| {
        if let Ok(mut tracker) = s.try_borrow_mut() {
            tracker.push(name);
        }
    });
    ScopeGuard
}

/// Забирает топ-N аллоцирующих методов за кадр и сбрасывает счётчики кадра.
pub fn take_frame_top_scopes(out: &mut [ScopeStat]) -> usize {
    SCOPES
        .try_with(|s| {
            s.try_borrow_mut()
                .map(|mut t| t.take_top_sorted(out))
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AllocSnapshot {
    pub count: u64,
    pub bytes: u64,
}

#[inline]
pub fn snapshot() -> AllocSnapshot {
    AllocSnapshot {
        count: ALLOC_COUNT.load(Ordering::Relaxed),
        bytes: ALLOC_BYTES.load(Ordering::Relaxed),
    }
}

pub fn measure_allocs<F: FnOnce()>(f: F) -> (u64, u64) {
    // Прогреваем TLS текущего потока до начала замера
    let before = thread_snapshot();
    f();
    let after = thread_snapshot();
    (
        after.count.saturating_sub(before.count),
        after.bytes.saturating_sub(before.bytes),
    )
}

pub fn measure_allocs_with_scopes<F: FnOnce()>(
    f: F,
    top_out: &mut [ScopeStat],
) -> (u64, u64, usize) {
    // Сбрасываем старые скоупы текущего потока и прогреваем TLS
    let mut dummy = [ScopeStat {
        name: "",
        count: 0,
        bytes: 0,
    }; 1];
    while take_frame_top_scopes(&mut dummy) > 0 {}

    let before = thread_snapshot();
    f();
    let after = thread_snapshot();

    let n = take_frame_top_scopes(top_out);
    (
        after.count.saturating_sub(before.count),
        after.bytes.saturating_sub(before.bytes),
        n,
    )
}

#[inline]
pub fn thread_snapshot() -> AllocSnapshot {
    AllocSnapshot {
        count: THREAD_ALLOC_COUNT.with(Cell::get),
        bytes: THREAD_ALLOC_BYTES.with(Cell::get),
    }
}

#[inline]
fn record_alloc(size: usize) {
    ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
    ALLOC_BYTES.fetch_add(size as u64, Ordering::Relaxed);
    let _ = THREAD_ALLOC_COUNT.try_with(|c| c.set(c.get() + 1));
    let _ = THREAD_ALLOC_BYTES.try_with(|b| b.set(b.get() + size as u64));
    let _ = SCOPES.try_with(|s| {
        if let Ok(mut tracker) = s.try_borrow_mut() {
            tracker.record(size);
        }
    });
}

unsafe impl GlobalAlloc for CountingAllocator {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_alloc(layout.size());
        unsafe { System.alloc(layout) }
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_alloc(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    #[inline]
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let added = new_size.saturating_sub(layout.size());
        record_alloc(added);
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    #[inline]
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
