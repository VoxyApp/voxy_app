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

// Внутренняя структура доступна только внутри модуля
struct ClockInner {
    start: Instant,
    frame_duration: Duration,
    mutex: Mutex<()>,
    condvar: Condvar,
    running: AtomicBool,
}

impl MediaClock {
    pub fn new(frame_duration: Duration, priority: Priority) -> Self {
        let inner = Arc::new(ClockInner {
            start: Instant::now(),
            frame_duration,
            mutex: Mutex::new(()),
            condvar: Condvar::new(),
            running: AtomicBool::new(true),
        });

        // Запускаем таймер
        let timer_inner = Arc::clone(&inner);
        thread::spawn(move || {
            set_thread_priority(priority);

            let mut frame = 0u64;

            while timer_inner.running.load(Ordering::Relaxed) {
                let target = timer_inner.start + timer_inner.frame_duration * (frame as u32);

                // Гибридное ожидание для точности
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

                // Будим все потоки
                timer_inner.condvar.notify_all();

                frame += 1;
            }
        });

        Self { inner }
    }

    /// Ждать следующий такт
    /// Доступно всем (и контроллеру, и клонам)
    pub fn wait_for_tick(&self) -> bool {
        let guard = self.inner.mutex.lock().unwrap();

        // Если таймер остановлен, сразу выходим
        if !self.inner.running.load(Ordering::Relaxed) {
            return false;
        }

        let _guard = self.inner.condvar.wait(guard).unwrap();

        // Проверяем после пробуждения
        self.inner.running.load(Ordering::Relaxed)
    }

    /// Создать клон, который может только ждать
    pub fn create_waiter(&self) -> ClockWaiter {
        ClockWaiter {
            inner: Arc::clone(&self.inner),
        }
    }

    /// Остановить таймер
    /// Доступно только владельцу (контроллеру)
    pub fn stop(&self) {
        self.inner.running.store(false, Ordering::Relaxed);
        self.inner.condvar.notify_all();
    }
}

/// Клон, который может только ждать такты
#[derive(Clone)]
pub struct ClockWaiter {
    inner: Arc<ClockInner>,
}

impl ClockWaiter {
    /// Ждать следующий такт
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
        // Просто ждём один тик через tokio::time::sleep
        lib_utils::runtime::tokio::time::sleep(self.inner.frame_duration).await;
        self.inner.running.load(Ordering::Relaxed)
    }
}
