//! Бенчмарки data plane: publish, broadcast, round-trip latency.
//!
//! Запуск:
//!   cargo bench --bench data_plane
//!   cargo bench --bench data_plane -- publish_and_recv

mod common;

use lib_utils::time::{Duration, Instant};

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};

use common::{AudioFrame, Topology};

/// Кадров за одну итерацию. Должно быть <= `CHANNEL_CAPACITY` (1024),
/// иначе `publish` начнёт блокироваться на заполненном буфере.
const FRAMES: usize = 512;

/// Публикация без чтения. Показывает чистую стоимость `Tx::send` в `Mux`.
/// После каждой итерации буферы дренятся, чтобы не копилось.
fn bench_publish_only(c: &mut Criterion) {
    let mut group = c.benchmark_group("publish_only");
    group.sample_size(50);
    group.measurement_time(Duration::from_secs(5));
    group.throughput(Throughput::Elements(FRAMES as u64));

    for n_subs in [1usize, 4, 16] {
        group.bench_with_input(
            BenchmarkId::from_parameter(n_subs),
            &n_subs,
            |b, &n_subs| {
                let topo = Topology::new(1, n_subs);
                let publisher = &topo.publishers[0];

                b.iter_custom(|iters| {
                    let mut total = Duration::ZERO;
                    for _ in 0..iters {
                        let t0 = Instant::now();
                        for seq in 0..FRAMES as u32 {
                            publisher
                                .publish(AudioFrame {
                                    seq,
                                    ..Default::default()
                                })
                                .expect("publish");
                        }
                        total += t0.elapsed();
                        topo.drain();
                    }
                    total
                });

                // topo.drop сработает на выходе из scope (BusHandler: Drop).
            },
        );
    }

    group.finish();
}

/// Публикация + чтение всеми подписчиками.
/// Синхронно, в одном потоке: publish N, потом recv N.
fn bench_publish_and_recv(c: &mut Criterion) {
    let mut group = c.benchmark_group("publish_and_recv");
    group.sample_size(50);
    group.measurement_time(Duration::from_secs(5));
    group.throughput(Throughput::Elements(FRAMES as u64));

    for n_subs in [1usize, 4, 16] {
        group.bench_with_input(
            BenchmarkId::from_parameter(n_subs),
            &n_subs,
            |b, &n_subs| {
                let topo = Topology::new(1, n_subs);
                let publisher = &topo.publishers[0];
                let streams = &topo.streams;

                b.iter_custom(|iters| {
                    let mut total = Duration::ZERO;
                    for _ in 0..iters {
                        let t0 = Instant::now();

                        for seq in 0..FRAMES as u32 {
                            publisher
                                .publish(AudioFrame {
                                    seq,
                                    ..Default::default()
                                })
                                .expect("publish");
                        }

                        for stream in streams {
                            for _ in 0..FRAMES {
                                let _ = stream.recv().expect("recv");
                            }
                        }

                        total += t0.elapsed();
                    }
                    total
                });

                // topo.drain() не нужен: recv всё выгреб.
            },
        );
    }

    group.finish();
}

/// Round-trip одного кадра: publish + recv всеми подписчиками.
/// Отражает минимальную latency через шину без реального context switch
/// (publish и recv в одном потоке).
fn bench_latency_roundtrip(c: &mut Criterion) {
    let mut group = c.benchmark_group("latency_roundtrip");
    group.sample_size(100);
    group.measurement_time(Duration::from_secs(5));

    for n_subs in [1usize, 4, 16] {
        group.bench_with_input(
            BenchmarkId::from_parameter(n_subs),
            &n_subs,
            |b, &n_subs| {
                let topo = Topology::new(1, n_subs);
                let publisher = &topo.publishers[0];
                let streams = &topo.streams;

                b.iter_custom(|iters| {
                    let mut total = Duration::ZERO;
                    for _ in 0..iters {
                        let t0 = Instant::now();

                        publisher.publish(AudioFrame::default()).expect("publish");
                        for stream in streams {
                            let _ = stream.recv().expect("recv");
                        }

                        total += t0.elapsed();
                    }
                    total
                });
            },
        );
    }

    group.finish();
}

/// Публикация с заполненным `Bytes` (480 f32 = 1920 байт) — проверка,
/// что clone payload'а не доминирует (Bytes — refcount, а не memcpy).
fn bench_publish_with_payload(c: &mut Criterion) {
    let mut group = c.benchmark_group("publish_with_payload");
    group.sample_size(50);
    group.measurement_time(Duration::from_secs(5));
    group.throughput(Throughput::Elements(FRAMES as u64));

    for n_subs in [1usize, 4, 16] {
        group.bench_with_input(
            BenchmarkId::from_parameter(n_subs),
            &n_subs,
            |b, &n_subs| {
                let topo = Topology::new(1, n_subs);
                let publisher = &topo.publishers[0];

                b.iter_custom(|iters| {
                    let mut total = Duration::ZERO;
                    for _ in 0..iters {
                        let t0 = Instant::now();
                        for seq in 0..FRAMES as u32 {
                            publisher
                                .publish(AudioFrame::with_buffer(seq, Duration::ZERO))
                                .expect("publish");
                        }
                        total += t0.elapsed();
                        topo.drain();
                    }
                    total
                });
            },
        );
    }

    group.finish();
}

criterion_group!(
    benches,
    bench_publish_only,
    bench_publish_and_recv,
    bench_latency_roundtrip,
    bench_publish_with_payload,
);
criterion_main!(benches);
