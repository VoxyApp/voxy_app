use std::cell::UnsafeCell;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use lib_protocol::bytes::BytesMut;

use super::StripCtx;
use crate::strip::{STRIP_MAX_W, StripEncoder};

pub const PARALLEL_STRIP_ROWS: usize = 32;

pub struct StripWorker {
    enc: StripEncoder,
    /// Упакованные датаграммы: подряд `[u16 len][bytes...]`.
    out: Vec<u8>,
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
    workers: UnsafeCell<Vec<StripWorker>>,
    payloads: UnsafeCell<Vec<usize>>,
}

// SAFETY: доступ к `workers[i]` и `payloads[i]` строго разделён барьером `generation`/`remaining`:
// во время работы ими владеет только воркер `i`, после `remaining == 0` — только главный поток.
unsafe impl Sync for Shared {}

struct State {
    generation: u64,
    remaining: usize,
    shutdown: bool,
    job: Option<Job>,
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
            .map(|_| StripWorker {
                enc: StripEncoder::default(),
                out: Vec::with_capacity(64 * 1024),
            })
            .collect();

        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                generation: 0,
                remaining: 0,
                shutdown: false,
                job: None,
            }),
            wake_workers: Condvar::new(),
            wake_main: Condvar::new(),
            workers: UnsafeCell::new(workers),
            payloads: UnsafeCell::new(vec![0; n_workers]),
        });

        let mut handles = Vec::with_capacity(n_workers);
        for id in 0..n_workers {
            let shared = Arc::clone(&shared);
            let handle = std::thread::Builder::new()
                .name(format!("voxy-strip-{id}"))
                .spawn(move || worker_loop(id, &shared))
                .ok()?;
            handles.push(handle);
        }

        Some(Self {
            shared,
            handles,
            n_workers,
        })
    }

    pub fn run(&mut self, ctx: &StripCtx<'_>, rows: &[usize], out: &mut BytesMut) -> usize {
        let active = self.n_workers.min(rows.len() / 4).max(1);
        let chunk_rows = rows.len().div_ceil(active);
        let active = rows.chunks(chunk_rows).len();

        {
            let mut st = self.shared.state.lock().unwrap();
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
                st = self.shared.wake_main.wait(st).unwrap();
            }
            st.job = None;
        }

        // SAFETY: все воркеры закончили (`remaining == 0`), у главного потока эксклюзивный доступ.
        let workers = unsafe { &*self.shared.workers.get() };
        let payloads = unsafe { &*self.shared.payloads.get() };
        let mut total = 0usize;
        for i in 0..active {
            total += payloads[i];
            out.extend_from_slice(&workers[i].out);
        }
        total
    }
}

impl Drop for StripPool {
    fn drop(&mut self) {
        {
            let mut st = self.shared.state.lock().unwrap();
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
            let mut st = shared.state.lock().unwrap();
            while st.generation == seen_gen {
                st = shared.wake_workers.wait(st).unwrap();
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
        let local_payload = unsafe {
            let ctx = &*ctx_ptr.cast::<StripCtx<'_>>();
            let all_rows = std::slice::from_raw_parts(rows_ptr, n_rows);
            let start = id * chunk_rows;
            let end = (start + chunk_rows).min(n_rows);
            let my_rows = &all_rows[start..end];

            let worker = &mut (&mut *shared.workers.get())[id];
            worker.out.clear();
            let mut hint_w = STRIP_MAX_W;
            let mut payload = 0usize;
            for &ty in my_rows {
                payload += ctx.encode_row(ty, &mut worker.enc, &mut hint_w, |hdr, data| {
                    worker.out.extend_from_slice(hdr);
                    worker.out.extend_from_slice(data);
                });
            }
            payload
        };

        unsafe {
            (&mut *shared.payloads.get())[id] = local_payload;
        }

        let mut st = shared.state.lock().unwrap();
        st.remaining -= 1;
        if st.remaining == 0 {
            shared.wake_main.notify_one();
        }
    }
}
