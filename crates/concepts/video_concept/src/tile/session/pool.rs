use std::cell::UnsafeCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use lib_protocol::bytes::BytesMut;

use super::StripCtx;
use crate::strip::{STRIP_MAX_W, StripEncoder};

pub const PARALLEL_STRIP_ROWS: usize = 32;

pub struct StripWorker {
    enc: StripEncoder,
    /// Упакованные датаграммы: подряд `[u16 len][bytes...]`.
    out: Vec<u8>,
    payload: usize,
}

struct Job {
    ctx: *const (),
    rows: *const usize,
    n_rows: usize,
    active_workers: usize,
    chunk_rows: usize,
}

// SAFETY: указатели в Job валидны до тех пор, пока `remaining > 0`,
// а главный поток блокируется в `run()` до `remaining == 0`.
unsafe impl Send for Job {}

struct Shared {
    state: Mutex<State>,
    wake_workers: Condvar,
    wake_main: Condvar,
    /// Отдельная ячейка на воркера: общий `&mut Vec` из нескольких потоков был бы UB.
    workers: Box<[UnsafeCell<StripWorker>]>,
}

// SAFETY: доступ к `workers[i]` строго разделён барьером `generation`/`remaining`:
// во время работы ими владеет только воркер `i`, после `remaining == 0` — только главный поток.
unsafe impl Sync for Shared {}

struct State {
    generation: u64,
    remaining: usize,
    shutdown: bool,
    failed: bool,
    job: Option<Job>,
}

impl Shared {
    // Отравленный мьютекс не повод паниковать: состояние меняется только целыми присваиваниями.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct StripPool {
    shared: Arc<Shared>,
    handles: Vec<JoinHandle<()>>,
    n_workers: usize,
}

impl StripPool {
    pub fn new() -> Option<Self> {
        let cores = lib_utils::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        if cores <= 1 {
            return None;
        }
        let n_workers = (cores / 2).clamp(2, 4);

        let workers = (0..n_workers)
            .map(|_| {
                UnsafeCell::new(StripWorker {
                    enc: StripEncoder::default(),
                    out: Vec::with_capacity(64 * 1024),
                    payload: 0,
                })
            })
            .collect();

        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                generation: 0,
                remaining: 0,
                shutdown: false,
                failed: false,
                job: None,
            }),
            wake_workers: Condvar::new(),
            wake_main: Condvar::new(),
            workers,
        });

        // Если поток не создался, `drop(pool)` остановит уже запущенные.
        let mut pool = Self {
            shared,
            handles: Vec::with_capacity(n_workers),
            n_workers,
        };
        for id in 0..n_workers {
            let shared = Arc::clone(&pool.shared);
            let handle = std::thread::Builder::new()
                .name(format!("voxy-strip-{id}"))
                .spawn(move || worker_loop(id, &shared))
                .ok()?;
            pool.handles.push(handle);
        }
        Some(pool)
    }

    /// `None`, если воркер запаниковал: `out` не тронут, кодируйте последовательно.
    pub fn run(&mut self, ctx: &StripCtx<'_>, rows: &[usize], out: &mut BytesMut) -> Option<usize> {
        let active = self.n_workers.min(rows.len() / 4).max(1);
        let chunk_rows = rows.len().div_ceil(active);
        let active = rows.chunks(chunk_rows).len();

        {
            let mut st = self.shared.lock();
            st.failed = false;
            st.job = Some(Job {
                ctx: (ctx as *const StripCtx<'_>).cast(),
                rows: rows.as_ptr(),
                n_rows: rows.len(),
                active_workers: active,
                chunk_rows,
            });
            st.remaining = active;
            st.generation += 1;
            self.shared.wake_workers.notify_all();

            while st.remaining > 0 {
                st = self
                    .shared
                    .wake_main
                    .wait(st)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            st.job = None;
            if st.failed {
                return None;
            }
        }

        let mut total = 0usize;
        for cell in &self.shared.workers[..active] {
            // SAFETY: все воркеры закончили (`remaining == 0`) и ячейки больше не трогают.
            let worker = unsafe { &*cell.get() };
            total += worker.payload;
            out.extend_from_slice(&worker.out);
        }
        Some(total)
    }
}

impl Drop for StripPool {
    fn drop(&mut self) {
        {
            let mut st = self.shared.lock();
            st.shutdown = true;
            st.generation += 1;
            self.shared.wake_workers.notify_all();
        }
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

fn worker_loop(id: usize, shared: &Shared) {
    let mut seen_gen = 0u64;
    loop {
        let job = {
            let mut st = shared.lock();
            while st.generation == seen_gen {
                st = shared
                    .wake_workers
                    .wait(st)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            seen_gen = st.generation;
            if st.shutdown {
                return;
            }
            let Some(j) = st.job.as_ref() else {
                continue;
            };
            if id >= j.active_workers {
                continue;
            }
            (j.ctx, j.rows, j.n_rows, j.chunk_rows)
        };

        let (ctx_ptr, rows_ptr, n_rows, chunk_rows) = job;
        // Паника не должна оставить главный поток ждать вечно.
        let ok = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: указатели живы, пока главный поток ждёт `remaining == 0`;
            // ячейку `id` сейчас трогает только этот воркер.
            let (ctx, all_rows, worker) = unsafe {
                (
                    &*ctx_ptr.cast::<StripCtx<'_>>(),
                    std::slice::from_raw_parts(rows_ptr, n_rows),
                    &mut *shared.workers[id].get(),
                )
            };
            let start = id * chunk_rows;
            let end = (start + chunk_rows).min(n_rows);
            worker.out.clear();
            worker.payload = 0;
            let mut hint_w = STRIP_MAX_W;
            for &ty in &all_rows[start..end] {
                let out = &mut worker.out;
                worker.payload += ctx.encode_row(ty, &mut worker.enc, &mut hint_w, |hdr, data| {
                    out.extend_from_slice(hdr);
                    out.extend_from_slice(data);
                });
            }
        }))
        .is_ok();

        let mut st = shared.lock();
        st.failed |= !ok;
        st.remaining -= 1;
        if st.remaining == 0 {
            shared.wake_main.notify_one();
        }
    }
}
