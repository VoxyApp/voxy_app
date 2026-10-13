//! Бенчмарки control plane: регистрация и снятие паблишеров/подписчиков.
//!
//! Запуск:
//!   cargo bench --bench control_plane
//!   cargo bench --bench control_plane -- add_publisher

mod common;

use std::{hint::black_box, time::Duration};

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};

use common::{AudioBus, pub_identity, sub_identity};
use lib_bus::prelude::*;

/// Полный жизненный цикл: spawn шины → add_publisher → shutdown.
/// Доминируется `thread::spawn` микрошины (~1 мс).
fn bench_add_publisher_full_cycle(c: &mut Criterion) {
    let mut group = c.benchmark_group("control_plane");
    group.sample_size(30);
    group.measurement_time(Duration::from_secs(5));

    group.bench_function("add_publisher_full_cycle", |b| {
        b.iter(|| {
            let bus = AudioBus::spawn();
            let pub_id = pub_identity(0);
            let sender = bus.add_publisher(pub_id).expect("add_publisher");
            black_box(&sender);
            bus.shutdown();
        });
    });

    group.finish();
}

/// add_publisher + remove_publisher в уже работающей шине.
/// Создание потоков амортизируется между итерациями.
fn bench_add_remove_publisher(c: &mut Criterion) {
    let mut group = c.benchmark_group("control_plane");
    group.sample_size(30);
    group.measurement_time(Duration::from_secs(5));

    group.bench_function("add_remove_publisher", |b| {
        let bus = AudioBus::spawn();
        let pub_id = pub_identity(0);

        b.iter(|| {
            let sender = bus.add_publisher(pub_id).expect("add_publisher");
            black_box(&sender);
            bus.remove_publisher(pub_id).expect("remove_publisher");
        });

        bus.shutdown();
    });

    group.finish();
}

/// add_subscriber + remove_subscriber. sub_id уникален на каждую итерацию,
/// чтобы не было коллизий в HashMap.
fn bench_add_remove_subscriber(c: &mut Criterion) {
    let mut group = c.benchmark_group("control_plane");
    group.sample_size(30);
    group.measurement_time(Duration::from_secs(5));

    group.bench_function("add_remove_subscriber", |b| {
        let bus = AudioBus::spawn();
        let pub_id = pub_identity(0);
        let _sender = bus.add_publisher(pub_id).expect("add_publisher");

        let mut counter: u32 = 0;
        b.iter(|| {
            let sub_id = sub_identity(counter as usize);
            counter = counter.wrapping_add(1);
            let stream = bus.add_subscriber(pub_id, sub_id).expect("add_subscriber");
            black_box(&stream);
            bus.remove_subscriber(pub_id, sub_id)
                .expect("remove_subscriber");
        });

        bus.shutdown();
    });

    group.finish();
}

/// Спавн N паблишеров в одной свежей шине.
fn bench_spawn_n_publishers(c: &mut Criterion) {
    let mut group = c.benchmark_group("spawn_n_publishers");
    group.sample_size(20);
    group.measurement_time(Duration::from_secs(5));

    for n in [1usize, 4, 16, 64] {
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, &n| {
            b.iter(|| {
                let bus = AudioBus::spawn();
                let mut senders = Vec::with_capacity(n);
                for i in 0..n {
                    let id = pub_identity(i);
                    let s = bus.add_publisher(id).expect("add_publisher");
                    senders.push(s);
                }
                black_box(&senders);
                bus.shutdown();
            });
        });
    }

    group.finish();
}

criterion_group!(
    benches,
    bench_add_publisher_full_cycle,
    bench_add_remove_publisher,
    bench_add_remove_subscriber,
    bench_spawn_n_publishers,
);
criterion_main!(benches);
