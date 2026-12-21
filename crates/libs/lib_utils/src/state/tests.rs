use crate::runtime::tokio;
use crate::state::StateHandle;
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
    writer.set(new_state.clone());

    assert_eq!(*reader.get_arc(), new_state);
    assert_eq!(*writer.get_arc(), new_state);
}

#[tokio::test]
async fn test_modify_simple() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, reader) = handle.split();

    writer.modify(|state| {
        state.counter = 42;
        state.authenticated = true;
    });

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
    let modified = writer.modify_if(|state| {
        state.counter += 1;
        true
    });
    assert!(modified);
    assert_eq!(reader.get_arc().counter, 1);

    // Не модифицируем — должно вернуть false и откатить
    let modified = writer.modify_if(|state| {
        state.counter += 1; // Это изменение будет откачено!
        false
    });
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
    writer.commit();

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

// ========== Тесты на панику ==========

#[tokio::test]
async fn test_modify_panic_rolls_back() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, reader) = handle.split();

    writer.modify(|s| s.counter = 10);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        writer.modify(|s| {
            s.counter = 999;
            panic!("boom");
        });
    }));
    assert!(result.is_err());
    assert_eq!(reader.get_arc().counter, 10);

    // writer остаётся рабочим
    writer.modify(|s| s.counter = 20);
    assert_eq!(reader.get_arc().counter, 20);
}

#[tokio::test]
async fn test_modify_if_panic_rolls_back() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, reader) = handle.split();

    writer.modify(|s| s.counter = 10);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        writer.modify_if(|s| {
            s.counter = 999;
            panic!("boom");
        });
    }));
    assert!(result.is_err());
    assert_eq!(reader.get_arc().counter, 10);
}

// ========== Тесты Множественных Читателей ==========

#[tokio::test]
async fn test_multiple_readers() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, reader1) = handle.split();

    let reader2 = reader1.subscribe();
    let reader3 = writer.subscribe();

    writer.modify(|state| {
        state.counter = 42;
    });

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
    writer.modify(|state| {
        state.counter = 1;
        state.authenticated = true;
        state.name = "first".to_string();
    });

    // Читатель видит ВСЕ изменения сразу
    let state = reader_clone.get_arc();
    assert_eq!(state.counter, 1);
    assert!(state.authenticated);
    assert_eq!(state.name, "first");

    // Еще одно атомарное обновление
    writer.modify(|state| {
        state.counter = 2;
        state.authenticated = false;
        state.name = "second".to_string();
    });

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
    writer.modify(|state| {
        state.counter = 42;
        state.authenticated = true;
    });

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
        writer.modify(|state| {
            state.counter = i;
        });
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
    writer.commit();

    // Должно работать без паники
    assert_eq!(writer.get_arc().counter, 42);
}

#[tokio::test]
async fn test_copy_on_write_with_readers() {
    let handle = StateHandle::new(LargeState::default());
    let (mut writer, reader) = handle.split();

    let reader2 = reader.subscribe(); // ref_count > 1

    // Модифицируем — должно создать копию
    writer.modify(|state| {
        state.counter = 42;
        state.data[0] = 1;
    });

    // Читатели видят обновление
    assert_eq!(reader.get_arc().counter, 42);
    assert_eq!(reader2.get_arc().counter, 42);
}

// ========== Конкурентные Тесты ==========

#[tokio::test(flavor = "multi_thread")]
async fn test_concurrent_readers_and_writer() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, reader) = handle.split();

    let num_readers = 10;
    let num_writes = 100;

    // Спавним читателей
    let mut reader_handles = Vec::new();
    for i in 0..num_readers {
        let mut reader = reader.subscribe();

        reader_handles.push(tokio::spawn(async move {
            let mut last_value = 0;
            loop {
                match reader.next_change().await {
                    Some(state) if state.counter >= num_writes => {
                        // Дошли до финального значения
                        last_value = state.counter;
                        break;
                    }
                    Some(state) => {
                        // Монотонность — главный инвариант watch
                        assert!(
                            state.counter >= last_value,
                            "Reader {}: non-monotonic {} < {}",
                            i,
                            state.counter,
                            last_value,
                        );
                        last_value = state.counter;
                    }
                    None => {
                        // Writer дропнут — выходим без зависания
                        break;
                    }
                }
            }
            // Каждый reader должен был увидеть финальное значение
            assert_eq!(last_value, num_writes, "Reader {} не дошёл до финала", i);
        }));
    }

    // Писатель
    let writer_handle = tokio::spawn(async move {
        for i in 1..=num_writes {
            writer.modify(|state| {
                state.counter = i;
            });
            // Даём читателям шанс проснуться, но без жёсткой синхронизации —
            // watch не очередь, промежуточные значения могут быть пропущены.
            tokio::task::yield_now().await;
        }
    });

    // Ждём завершения писателя
    writer_handle.await.unwrap();

    // Ждём всех читателей — они должны увидеть финальное значение
    // и завершиться (writer дропнут, next_change вернёт None).
    for handle in reader_handles {
        handle.await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn test_no_deadlock_with_multiple_readers() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, reader) = handle.split();

    let readers: Vec<_> = (0..10).map(|_| reader.subscribe()).collect();

    // Писатель модифицирует состояние
    let writer_handle = tokio::spawn(async move {
        for i in 0..100 {
            writer.modify(|state| {
                state.counter = i;
            });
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
async fn test_writer_works_without_readers() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, reader) = handle.split();

    drop(reader); // все читатели ушли

    writer.modify(|s| s.counter = 42);

    // writer остаётся консистентным
    assert_eq!(writer.get_arc().counter, 42);
}

#[tokio::test]
async fn test_reader_created_after_writes_sees_latest() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, _reader) = handle.split();

    // пишем без читателей
    writer.modify(|s| s.counter = 42);

    // потом создаём читателя
    let reader = writer.subscribe();
    assert_eq!(reader.get_arc().counter, 42);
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

    writer.modify(|v| *v = 100);
    assert_eq!(*reader.get_arc(), 100);
}

#[tokio::test]
async fn test_with_option() {
    let handle = StateHandle::new(None::<String>);
    let (mut writer, reader) = handle.split();

    writer.modify(|v| *v = Some("hello".to_string()));
    assert_eq!(*reader.get_arc(), Some("hello".to_string()));
}

#[tokio::test]
async fn test_with_vec() {
    let handle = StateHandle::new(Vec::<i32>::new());
    let (mut writer, reader) = handle.split();

    writer.modify(|v| {
        v.push(1);
        v.push(2);
        v.push(3);
    });

    assert_eq!(*reader.get_arc(), vec![1, 2, 3]);
}

// ========== Тесты Производительности ==========

#[tokio::test]
async fn bench_read_performance() {
    let handle = StateHandle::new(TestState::new("test"));
    let (_, reader) = handle.split();

    let start = crate::time::Instant::now();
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

    let start = crate::time::Instant::now();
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

    let start = crate::time::Instant::now();
    for i in 0..10_000 {
        writer.modify(|state| {
            state.counter = i;
        });
    }
    let duration = start.elapsed();

    println!(
        "10,000 writes: {:?} ({:.1} µs/write)",
        duration,
        duration.as_micros() as f64 / 10_000.0
    );
}

// ========== Тесты get_arc_and_update и паттерна select! ==========

#[tokio::test]
async fn test_get_arc_and_update_marks_seen_for_cloned_reader() {
    let handle = StateHandle::new(TestState::new("v0"));
    let (mut writer, reader) = handle.split();

    // Пишем v1, но исходный reader его ещё не помечал как просмотренное.
    writer.modify(|s| s.counter = 1);

    // Клон наследует старую версию seen от reader.
    let mut sub = reader.clone();
    assert_eq!(sub.get_arc_and_update().counter, 1);

    // После get_arc_and_update следующий next_change НЕ должен сработать мгновенно (нет spin-loop).
    assert!(
        tokio::time::timeout(Duration::from_millis(30), sub.next_change())
            .await
            .is_err(),
        "next_change сработал повторно на уже прочитанном значении"
    );

    // Новое изменение должно разбудить читателя.
    writer.modify(|s| s.counter = 2);
    let next = tokio::time::timeout(Duration::from_millis(100), sub.next_change())
        .await
        .expect("timeout")
        .expect("writer alive");
    assert_eq!(next.counter, 2);
}

#[tokio::test]
async fn test_get_arc_and_update_no_lost_wakeup() {
    let handle = StateHandle::new(TestState::new("v0"));
    let (mut writer, mut reader) = handle.split();

    // Прочитали v0, зафиксировали версию.
    assert_eq!(reader.get_arc_and_update().counter, 0);

    // Запись случилась ДО вызова next_change().await — пробуждение не должно потеряться.
    writer.modify(|s| s.counter = 1);

    let next = tokio::time::timeout(Duration::from_millis(50), reader.next_change())
        .await
        .expect("wakeup lost")
        .expect("writer alive");
    assert_eq!(next.counter, 1);
}

#[tokio::test]
async fn test_next_change_coalesces_burst_without_double_fire() {
    let handle = StateHandle::new(TestState::new("v0"));
    let (mut writer, mut reader) = handle.split();

    // Несколько записей подряд, пока читатель не слушает.
    for i in 1..=5 {
        writer.modify(|s| s.counter = i);
    }

    // Должны получить последнее значение ровно один раз.
    let latest = tokio::time::timeout(Duration::from_millis(50), reader.next_change())
        .await
        .expect("timeout")
        .expect("writer alive");
    assert_eq!(latest.counter, 5);

    // Повторного срабатывания на том же значении быть не должно.
    assert!(
        tokio::time::timeout(Duration::from_millis(30), reader.next_change())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn test_select_loop_migration_pattern() {
    let handle = StateHandle::new(TestState::new("quic"));
    let (mut writer, reader) = handle.split();

    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        let mut r = reader.subscribe();
        let current = r.get_arc_and_update();
        assert_eq!(current.name, "quic");
        let _ = ready_tx.send(());

        tokio::select! {
            biased;
            changed = r.next_change() => changed.map(|s| s.name.clone()),
            _ = sleep(Duration::from_secs(1)) => Some("timeout".to_string()),
        }
    });

    ready_rx.await.unwrap();
    writer.set(TestState::new("ws_udp"));

    let result = task.await.unwrap();
    assert_eq!(result.as_deref(), Some("ws_udp"));
}

// ========== Тесты отсутствия ложных пробуждений и видимости shadow ==========

#[tokio::test]
async fn test_modify_if_false_and_rollback_do_not_notify() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, mut reader) = handle.split();

    assert!(!writer.modify_if(|s| {
        s.counter = 99;
        false
    }));

    writer.begin_modify().counter = 77;
    writer.rollback();

    // Ни modify_if(false), ни rollback не должны будить next_change.
    assert!(
        tokio::time::timeout(Duration::from_millis(30), reader.next_change())
            .await
            .is_err()
    );
    assert_eq!(reader.get_arc().counter, 0);
}

#[tokio::test]
async fn test_uncommitted_shadow_invisible_until_commit() {
    let handle = StateHandle::new(TestState::new("initial"));
    let (mut writer, reader) = handle.split();

    // Несколько последовательных begin_modify до commit.
    writer.begin_modify().counter = 10;
    writer.begin_modify().name = "draft".to_string();

    // Ни читатели, ни writer.get_arc() не видят незакоммиченную тень.
    assert_eq!(reader.get_arc().counter, 0);
    assert_eq!(reader.get_arc().name, "initial");
    assert_eq!(writer.get_arc().counter, 0);

    writer.commit();

    assert_eq!(reader.get_arc().counter, 10);
    assert_eq!(reader.get_arc().name, "draft");
}

#[tokio::test]
async fn test_snapshot_isolation_and_cow_pointer() {
    let handle = StateHandle::new(TestState::new("v1"));
    let (mut writer, reader) = handle.split();

    let snap1 = reader.get_arc();
    writer.modify(|s| {
        s.counter = 42;
        s.name = "v2".to_string();
    });
    let snap2 = reader.get_arc();

    // Старый снапшот не мутировался и указывает на другой Arc.
    assert_eq!(snap1.counter, 0);
    assert_eq!(snap1.name, "v1");
    assert_eq!(snap2.counter, 42);
    assert!(!Arc::ptr_eq(&snap1, &snap2));
}

// ========== Краевые случаи wait_for и subscribe ==========

#[tokio::test]
async fn test_wait_for_no_redundant_eval_and_marks_seen() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, mut reader) = handle.split();

    // Обновили до входа в wait_for (предикат ещё false).
    writer.modify(|s| s.counter = 1);

    let calls = Arc::new(AtomicUsize::new(0));
    let calls_bg = calls.clone();

    let waiter = tokio::spawn(async move {
        let state = reader
            .wait_for(|s| {
                calls_bg.fetch_add(1, Ordering::SeqCst);
                s.counter == 2
            })
            .await;
        assert_eq!(state.counter, 2);

        // После возврата из wait_for значение 2 уже должно считаться просмотренным.
        assert!(
            tokio::time::timeout(Duration::from_millis(30), reader.next_change())
                .await
                .is_err(),
            "next_change после wait_for сработал на том же значении"
        );
    });

    sleep(Duration::from_millis(15)).await;
    writer.modify(|s| s.counter = 2);
    waiter.await.unwrap();

    // Ровно 2 вызова предиката: на counter=1 и на counter=2 (без холостого повтора на 1).
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn test_wait_for_sees_final_write_before_writer_drop() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, mut reader) = handle.split();

    writer.modify(|s| {
        s.authenticated = true;
        s.counter = 7;
    });
    drop(writer);

    let state = reader.wait_for(|s| s.authenticated).await;
    assert!(state.authenticated);
    assert_eq!(state.counter, 7);
}

#[tokio::test]
async fn test_writer_subscribe_starts_as_seen() {
    let handle = StateHandle::new(TestState::new("test"));
    let (mut writer, _reader) = handle.split();

    writer.modify(|s| s.counter = 5);

    // Новый reader от writer видит 5, но ждёт только БУДУЩИХ изменений.
    let mut fresh = writer.subscribe();
    assert_eq!(fresh.get_arc().counter, 5);
    assert!(
        tokio::time::timeout(Duration::from_millis(30), fresh.next_change())
            .await
            .is_err()
    );
}
