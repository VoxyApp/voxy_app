use lib_thread::{Priority, set_thread_priority};
use lib_utils::thread;
use lib_utils::time::{Duration, Instant};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};

pub struct MediaClock {
    inner: Arc<ClockInner>,
}

struct ClockInner {
    start: Instant,
    frame_duration: Duration,
    mutex: Mutex<()>,
    condvar: Condvar,
    running: AtomicBool,
    // Только для wasm: shared counter, который инкрементит tick-task.
    // Все waiters ждут одно и то же значение → синхронизированы как notify_all.
    #[cfg(target_arch = "wasm32")]
    current_tick: std::sync::atomic::AtomicU64,
}

impl MediaClock {
    pub fn new(frame_duration: Duration, priority: Priority) -> Self {
        let inner = Arc::new(ClockInner {
            start: Instant::now(),
            frame_duration,
            mutex: Mutex::new(()),
            condvar: Condvar::new(),
            running: AtomicBool::new(true),
            #[cfg(target_arch = "wasm32")]
            current_tick: std::sync::atomic::AtomicU64::new(0),
        });

        #[cfg(not(target_arch = "wasm32"))]
        {
            let timer_inner = Arc::clone(&inner);
            thread::spawn(move || {
                set_thread_priority(priority);
                let mut frame = 0u64;
                while timer_inner.running.load(Ordering::Relaxed) {
                    let target = timer_inner.start + timer_inner.frame_duration * (frame as u32);
                    loop {
                        let now = Instant::now();
                        if now >= target {
                            break;
                        }
                        let remaining = target - now;
                        if remaining > Duration::from_millis(2) {
                            thread::sleep(remaining - Duration::from_millis(1));
                        } else {
                            std::hint::spin_loop();
                        }
                    }
                    timer_inner.condvar.notify_all();
                    frame += 1;
                }
            });
        }

        #[cfg(target_arch = "wasm32")]
        {
            // Async tick-task вместо OS-thread.
            // Засыпает до момента тика, инкрементит current_tick.
            // Не блокирует event loop (sleep = yield).
            let timer_inner = Arc::clone(&inner);
            lib_utils::runtime::tokio::spawn(async move {
                let mut frame = 0u64;
                while timer_inner.running.load(Ordering::Relaxed) {
                    frame += 1;
                    // target для frame=1 → start + 0*dur = t=0
                    // target для frame=2 → start + 1*dur = t=20ms
                    // (совпадает с native: первый notify_all в t=0)
                    let target =
                        timer_inner.start + timer_inner.frame_duration * ((frame - 1) as u32);
                    let now = Instant::now();
                    if target > now {
                        let rem = target - now;
                        lib_utils::runtime::tokio::time::sleep(rem).await;
                    }
                    timer_inner.current_tick.store(frame, Ordering::Release);
                }
            });
        }

        Self { inner }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait_for_tick(&self) -> bool {
        let guard = self.inner.mutex.lock().unwrap();
        if !self.inner.running.load(Ordering::Relaxed) {
            return false;
        }
        let _guard = self.inner.condvar.wait(guard).unwrap();
        self.inner.running.load(Ordering::Relaxed)
    }

    pub fn create_waiter(&self) -> ClockWaiter {
        ClockWaiter {
            inner: Arc::clone(&self.inner),
        }
    }

    pub fn stop(&self) {
        self.inner.running.store(false, Ordering::Relaxed);
        self.inner.condvar.notify_all();
    }
}

#[derive(Clone)]
pub struct ClockWaiter {
    inner: Arc<ClockInner>,
}

impl ClockWaiter {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait_for_tick(&self) -> bool {
        let guard = self.inner.mutex.lock().unwrap();
        if !self.inner.running.load(Ordering::Relaxed) {
            return false;
        }
        let _guard = self.inner.condvar.wait(guard).unwrap();
        self.inner.running.load(Ordering::Relaxed)
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn wait_for_tick_async(&self) -> bool {
        if !self.inner.running.load(Ordering::Relaxed) {
            return false;
        }

        // Ждём именно СЛЕДУЮЩИЙ тик от shared counter.
        // Все waiters (MicSource, SpeakersSink) ждут одно и то же —
        // синхронизированы так же, как notify_all на native.
        let target = self.inner.current_tick.load(Ordering::Acquire) + 1;

        loop {
            if !self.inner.running.load(Ordering::Relaxed) {
                return false;
            }
            if self.inner.current_tick.load(Ordering::Acquire) >= target {
                return true;
            }
            // Опрос: 4–16 мс шагом (setTimeout). За 20 мс тик — 2–5 опросов.
            // Если повезёт с +atomics — используй crate::yield_fast (но
            // lib_media не зависит от vibraudio-web, поэтому sleep проще).
            lib_utils::runtime::tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }
}
