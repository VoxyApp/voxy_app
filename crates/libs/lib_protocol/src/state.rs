use std::{clone, sync::Arc};
use tokio::sync::watch;

#[cfg(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
))]
use tokio_with_wasm as tokio;

#[cfg(not(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
)))]
use tokio;

pub struct StateHandle<T: Clone + Send + Sync + 'static> {
    tx: watch::Sender<Arc<T>>,
    rx: watch::Receiver<Arc<T>>,
}

impl<T: Clone + Send + Sync + 'static> StateHandle<T> {
    pub fn new(initial: T) -> Self {
        let (tx, rx) = watch::channel(Arc::new(initial));
        Self { tx, rx }
    }

    pub fn split(self) -> (StateWriter<T>, StateReader<T>) {
        (StateWriter::new(self.tx), StateReader::new(self.rx))
    }
}

pub struct StateWriter<T: Clone + Send + Sync + 'static> {
    tx: watch::Sender<Arc<T>>,
    shadow: Arc<T>,
}

impl<T: Clone + Send + Sync + 'static> StateWriter<T> {
    fn new(tx: watch::Sender<Arc<T>>) -> Self {
        let shadow = tx.borrow().clone();
        Self { tx, shadow }
    }

    /// Начать модификацию — получить мутабельный доступ к shadow копии
    pub fn begin_modify(&mut self) -> &mut T {
        // Если единственный владелец, можно выполнить преобразование
        if Arc::strong_count(&self.shadow) == 1 {
            unsafe {
                let ptr = Arc::as_ptr(&self.shadow) as *mut T;
                return &mut *ptr;
            }
        }

        // Делаем мутабельную копию shadow если нужно
        Arc::make_mut(&mut self.shadow)
    }

    /// Применить изменения — атомарно подменить Arc и уведомить читателей
    pub fn commit(&mut self) -> Result<()> {
        self.tx
            .send(self.shadow.clone())
            .map_err(|_| StateError::NoReceivers)?;
        Ok(())
    }

    /// Отменить изменения — вернуться к последней закоммиченной версии
    pub fn rollback(&mut self) {
        self.shadow = self.tx.borrow().clone();
    }

    /// Модифицировать и сразу закоммитить
    pub fn modify<F>(&mut self, f: F) -> Result<()>
    where
        F: FnOnce(&mut T),
    {
        f(self.begin_modify());
        self.commit()
    }

    /// Модифицировать с предикатом — коммитить только если изменилось
    pub fn modify_if<F>(&mut self, mut f: F) -> Result<bool>
    where
        F: FnMut(&mut T) -> bool,
    {
        let value = self.begin_modify();
        let modified = f(value);

        if modified {
            self.commit()?;
            Ok(true)
        } else {
            self.rollback();
            Ok(false)
        }
    }

    /// Атомарная замена всего значения
    pub fn set(&mut self, value: T) -> Result<()> {
        self.shadow = Arc::new(value);
        self.commit()
    }

    /// Получить текущее значение
    pub fn get_arc(&self) -> Arc<T> {
        self.get().clone()
    }

    /// Получить текущее значение
    pub fn get<'a>(&'a self) -> tokio::sync::watch::Ref<'a, Arc<T>> {
        self.tx.borrow()
    }

    /// Создать новый reader
    pub fn subscribe(&self) -> StateReader<T> {
        StateReader::new(self.tx.subscribe())
    }
}

#[derive(Debug)]
pub struct StateReader<T: Clone + Send + Sync + 'static> {
    rx: watch::Receiver<Arc<T>>,
}

impl<T: Clone + Send + Sync + 'static> StateReader<T> {
    fn new(rx: watch::Receiver<Arc<T>>) -> Self {
        Self { rx }
    }

    /// Получить текущее значение
    pub fn get<'a>(&'a self) -> tokio::sync::watch::Ref<'a, Arc<T>> {
        self.rx.borrow()
    }

    /// Получить текущее значение
    pub fn get_arc(&self) -> Arc<T> {
        self.rx.borrow().clone()
    }

    /// Подождать изменений
    pub async fn wait_for<F>(&mut self, mut predicate: F) -> Arc<T>
    where
        F: FnMut(&T) -> bool,
    {
        loop {
            let current = self.get_arc();
            if predicate(&current) {
                return current;
            }

            if self.rx.changed().await.is_err() {
                return self.get_arc();
            }
        }
    }

    /// Подождать следующего изменения
    pub async fn next_change(&mut self) -> Option<Arc<T>> {
        self.rx.changed().await.ok()?;
        Some(self.get_arc())
    }

    /// Создать новый reader
    pub fn subscribe(&self) -> StateReader<T> {
        StateReader::new(self.rx.clone())
    }
}

impl<T: Clone + Send + Sync + 'static> clone::Clone for StateReader<T> {
    fn clone(&self) -> Self {
        self.subscribe()
    }
}

pub type Result<T> = core::result::Result<T, StateError>;

#[derive(Debug)]
pub enum StateError {
    NoReceivers,
}

impl core::fmt::Display for StateError {
    fn fmt(&self, fmt: &mut core::fmt::Formatter) -> core::result::Result<(), core::fmt::Error> {
        write!(fmt, "{self:?}")
    }
}

impl std::error::Error for StateError {}

// libs/lib_protocol/src/state/tests.rs

#[cfg(test)]
mod tests {
    use crate::state::{StateError, StateHandle};
    use std::hint::black_box;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::time::{Duration, sleep};

    // ========== Тестовые Структуры ==========

    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    struct TestState {
        counter: usize,
        authenticated: bool,
        name: String,
    }

    impl TestState {
        fn new(name: impl Into<String>) -> Self {
            Self {
                counter: 0,
                authenticated: false,
                name: name.into(),
            }
        }
    }

    // ========== Базовые Тесты ==========

    #[tokio::test]
    async fn test_new_and_split() {
        let initial = TestState::new("test");
        let handle = StateHandle::new(initial.clone());
        let (writer, reader) = handle.split();

        assert_eq!(*reader.get_arc(), initial);
        assert_eq!(*writer.get_arc(), initial);
    }

    #[tokio::test]
    async fn test_set_and_get() {
        let handle = StateHandle::new(TestState::new("initial"));
        let (mut writer, reader) = handle.split();

        let new_state = TestState::new("updated");
        writer.set(new_state.clone()).unwrap();

        assert_eq!(*reader.get_arc(), new_state);
        assert_eq!(*writer.get_arc(), new_state);
    }

    #[tokio::test]
    async fn test_modify_simple() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, reader) = handle.split();

        writer
            .modify(|state| {
                state.counter = 42;
                state.authenticated = true;
            })
            .unwrap();

        let state = reader.get_arc();
        assert_eq!(state.counter, 42);
        assert!(state.authenticated);
        assert_eq!(state.name, "test");
    }

    #[tokio::test]
    async fn test_modify_if_modified() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, reader) = handle.split();

        // Модифицируем — должно вернуть true
        let modified = writer
            .modify_if(|state| {
                state.counter += 1;
                true
            })
            .unwrap();
        assert!(modified);
        assert_eq!(reader.get_arc().counter, 1);

        // Не модифицируем — должно вернуть false и откатить
        let modified = writer
            .modify_if(|state| {
                state.counter += 1; // Это изменение будет откачено!
                false
            })
            .unwrap();
        assert!(!modified);
        assert_eq!(reader.get_arc().counter, 1); // Не изменилось!
    }

    #[tokio::test]
    async fn test_begin_modify_and_commit() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, reader) = handle.split();

        {
            let value = writer.begin_modify();
            value.counter = 100;
            value.name = "modified".to_string();
        }
        writer.commit().unwrap();

        let state = reader.get_arc();
        assert_eq!(state.counter, 100);
        assert_eq!(state.name, "modified");
    }

    #[tokio::test]
    async fn test_begin_modify_and_rollback() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, reader) = handle.split();

        let original = reader.get_arc().clone();

        {
            let value = writer.begin_modify();
            value.counter = 999;
            value.name = "changed".to_string();
        }
        writer.rollback();

        assert_eq!(*reader.get_arc(), *original);
    }

    // ========== Тесты Множественных Читателей ==========

    #[tokio::test]
    async fn test_multiple_readers() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, reader1) = handle.split();

        let reader2 = reader1.subscribe();
        let reader3 = writer.subscribe();

        writer
            .modify(|state| {
                state.counter = 42;
            })
            .unwrap();

        assert_eq!(reader1.get_arc().counter, 42);
        assert_eq!(reader2.get_arc().counter, 42);
        assert_eq!(reader3.get_arc().counter, 42);
    }

    #[tokio::test]
    async fn test_readers_see_atomic_updates() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, reader) = handle.split();

        let reader_clone = reader.subscribe();

        // Модифицируем несколько полей
        writer
            .modify(|state| {
                state.counter = 1;
                state.authenticated = true;
                state.name = "first".to_string();
            })
            .unwrap();

        // Читатель видит ВСЕ изменения сразу
        let state = reader_clone.get_arc();
        assert_eq!(state.counter, 1);
        assert!(state.authenticated);
        assert_eq!(state.name, "first");

        // Еще одно атомарное обновление
        writer
            .modify(|state| {
                state.counter = 2;
                state.authenticated = false;
                state.name = "second".to_string();
            })
            .unwrap();

        let state = reader.get_arc();
        assert_eq!(state.counter, 2);
        assert!(!state.authenticated);
        assert_eq!(state.name, "second");
    }

    // ========== Асинхронные Тесты ==========

    #[tokio::test]
    async fn test_wait_for() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, mut reader) = handle.split();

        // Спавним задачу, которая ждет аутентификации
        let handle = tokio::spawn(async move {
            let state = reader.wait_for(|s| s.authenticated).await;
            assert!(state.authenticated);
            assert_eq!(state.counter, 42);
        });

        // Даем время на ожидание
        sleep(Duration::from_millis(10)).await;

        // Обновляем состояние
        writer
            .modify(|state| {
                state.counter = 42;
                state.authenticated = true;
            })
            .unwrap();

        // Ждем завершения
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn test_wait_for_immediate_return() {
        let handle = StateHandle::new(TestState {
            counter: 0,
            authenticated: true,
            name: "test".to_string(),
        });
        let (_, mut reader) = handle.split();

        // Должно вернуться сразу, так как предикат уже true
        let state = reader.wait_for(|s| s.authenticated).await;
        assert!(state.authenticated);
    }

    #[tokio::test]
    async fn test_next_change() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, mut reader) = handle.split();

        // Спавним задачу, которая ждет изменений
        let handle = tokio::spawn(async move {
            let mut changes = Vec::new();

            while let Some(state) = reader.next_change().await {
                changes.push(state.counter);
                if state.counter >= 3 {
                    break;
                }
            }

            changes
        });

        sleep(Duration::from_millis(10)).await;

        // Отправляем несколько обновлений
        for i in 1..=3 {
            writer
                .modify(|state| {
                    state.counter = i;
                })
                .unwrap();
            sleep(Duration::from_millis(5)).await;
        }

        let changes = handle.await.unwrap();
        assert_eq!(changes, vec![1, 2, 3]);
    }

    // ========== Copy-on-Write Тесты ==========

    #[derive(Debug, Clone)]
    struct LargeState {
        data: [u8; 1024],
        counter: usize,
    }

    impl LargeState {
        pub fn default() -> Self {
            LargeState {
                data: [1u8; 1024],
                counter: 0,
            }
        }
    }

    #[tokio::test]
    async fn test_copy_on_write_single_owner() {
        let handle = StateHandle::new(LargeState::default());
        let (mut writer, _reader) = handle.split();

        // Начинаем модификацию когда reader еще не создан (ref_count == 1)
        {
            let value = writer.begin_modify();
            value.counter = 42;
            value.data[0] = 1;
        }
        writer.commit().unwrap();

        // Должно работать без паники
        assert_eq!(writer.get_arc().counter, 42);
    }

    #[tokio::test]
    async fn test_copy_on_write_with_readers() {
        let handle = StateHandle::new(LargeState::default());
        let (mut writer, reader) = handle.split();

        let reader2 = reader.subscribe(); // ref_count > 1

        // Модифицируем — должно создать копию
        writer
            .modify(|state| {
                state.counter = 42;
                state.data[0] = 1;
            })
            .unwrap();

        // Читатели видят обновление
        assert_eq!(reader.get_arc().counter, 42);
        assert_eq!(reader2.get_arc().counter, 42);
    }

    // ========== Конкурентные Тесты ==========

    #[tokio::test(flavor = "multi_thread")]
    async fn test_concurrent_readers_and_writer() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, reader) = handle.split();

        let counter = Arc::new(AtomicUsize::new(0));
        let num_readers = 10;
        let num_writes = 100;

        // Спавним читателей
        let mut reader_handles = Vec::new();
        for i in 0..num_readers {
            let mut reader = reader.subscribe();
            let counter_clone = counter.clone();

            reader_handles.push(tokio::spawn(async move {
                let mut last_value = 0;
                while last_value < num_writes {
                    if let Some(state) = reader.next_change().await {
                        let current = state.counter;
                        assert!(
                            current >= last_value,
                            "Reader {}: {} < {}",
                            i,
                            current,
                            last_value
                        );
                        last_value = current;
                        counter_clone.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }));
        }

        // Писатель
        let writer_handle = tokio::spawn(async move {
            for i in 1..=num_writes {
                writer
                    .modify(|state| {
                        state.counter = i;
                    })
                    .unwrap();
                sleep(Duration::from_micros(100)).await;
            }
        });

        // Ждем завершения
        writer_handle.await.unwrap();
        for handle in reader_handles {
            handle.await.unwrap();
        }

        // Каждый читатель должен был увидеть num_writes обновлений
        assert_eq!(counter.load(Ordering::Relaxed), num_readers * num_writes);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_no_deadlock_with_multiple_readers() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, reader) = handle.split();

        let readers: Vec<_> = (0..10).map(|_| reader.subscribe()).collect();

        // Писатель модифицирует состояние
        let writer_handle = tokio::spawn(async move {
            for i in 0..100 {
                writer
                    .modify(|state| {
                        state.counter = i;
                    })
                    .unwrap();
                tokio::task::yield_now().await;
            }
        });

        // Читатели постоянно читают
        let reader_handles: Vec<_> = readers
            .into_iter()
            .map(|mut r| tokio::spawn(async move { while let Some(_) = r.next_change().await {} }))
            .collect();

        // Всё должно завершиться без дедлоков
        writer_handle.await.unwrap();
        for handle in reader_handles {
            handle.abort();
        }
    }

    // ========== Тесты на Ошибки ==========

    #[tokio::test]
    async fn test_no_receivers_error() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, reader) = handle.split();

        // Дропаем единственного читателя
        drop(reader);

        // Попытка коммита должна вернуть ошибку
        let result = writer.modify(|state| {
            state.counter = 42;
        });
        assert!(matches!(result, Err(StateError::NoReceivers)));
    }

    #[tokio::test]
    async fn test_wait_for_returns_on_writer_drop() {
        let handle = StateHandle::new(TestState::new("test"));
        let (writer, mut reader) = handle.split();

        // Дропаем писателя
        drop(writer);

        // wait_for должен вернуть последнее значение
        let state = reader.wait_for(|_| false).await; // Предикат никогда не true
        assert_eq!(state.name, "test");
    }

    #[tokio::test]
    async fn test_next_change_returns_none_on_writer_drop() {
        let handle = StateHandle::new(TestState::new("test"));
        let (writer, mut reader) = handle.split();

        // Дропаем писателя
        drop(writer);

        // next_change должен вернуть None
        assert!(reader.next_change().await.is_none());
    }

    // ========== Тесты для Разных Типов ==========

    #[tokio::test]
    async fn test_with_primitive_types() {
        let handle = StateHandle::new(42usize);
        let (mut writer, reader) = handle.split();

        writer.modify(|v| *v = 100).unwrap();
        assert_eq!(*reader.get_arc(), 100);
    }

    #[tokio::test]
    async fn test_with_option() {
        let handle = StateHandle::new(None::<String>);
        let (mut writer, reader) = handle.split();

        writer.modify(|v| *v = Some("hello".to_string())).unwrap();
        assert_eq!(*reader.get_arc(), Some("hello".to_string()));
    }

    #[tokio::test]
    async fn test_with_vec() {
        let handle = StateHandle::new(Vec::<i32>::new());
        let (mut writer, reader) = handle.split();

        writer
            .modify(|v| {
                v.push(1);
                v.push(2);
                v.push(3);
            })
            .unwrap();

        assert_eq!(*reader.get_arc(), vec![1, 2, 3]);
    }

    // ========== Тесты Производительности ==========

    #[tokio::test]
    async fn bench_read_performance() {
        let handle = StateHandle::new(TestState::new("test"));
        let (_, reader) = handle.split();

        let start = lib_utils::time::Instant::now();
        for _ in 0..100_000 {
            let _ = black_box(reader.get());
        }
        let duration = start.elapsed();

        println!(
            "100,000 reads: {:?} ({:.1} ns/read)",
            duration,
            duration.as_nanos() as f64 / 100_000.0
        );
        // Ожидаем < 50ns на чтение
    }

    #[tokio::test]
    async fn bench_read_arc_performance() {
        let handle = StateHandle::new(TestState::new("test"));
        let (_, reader) = handle.split();

        let start = lib_utils::time::Instant::now();
        for _ in 0..100_000 {
            let _ = black_box(reader.get_arc());
        }
        let duration = start.elapsed();

        println!(
            "100,000 arc reads: {:?} ({:.1} ns/read)",
            duration,
            duration.as_nanos() as f64 / 100_000.0
        );
        // Ожидаем < 50ns на чтение
    }

    #[tokio::test]
    async fn bench_write_performance() {
        let handle = StateHandle::new(TestState::new("test"));
        let (mut writer, _reader) = handle.split();

        let start = lib_utils::time::Instant::now();
        for i in 0..10_000 {
            writer
                .modify(|state| {
                    state.counter = i;
                })
                .unwrap();
        }
        let duration = start.elapsed();

        println!(
            "10,000 writes: {:?} ({:.1} µs/write)",
            duration,
            duration.as_micros() as f64 / 10_000.0
        );
    }
}
