//! Бенчмарки хранения сообщений беседы (`voxy_ui::message_store`).
//!
//! «Неограниченное» хранение (`max_messages = usize::MAX / 4`) моделирует прежнее поведение —
//! мастер только растёт; «ограниченное» — конфиг по умолчанию. Сравнивать нужно их.
//!
//! Запуск: `cargo bench -p app --bench message_store`.

use std::hint::black_box;
use std::sync::Arc;

use app::voxy_ui::message_store::{Origin, Page, SegmentedMaster, StoreConfig};
use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};

type Store = SegmentedMaster<u32, String>;

const TOP: u32 = 100_000;
const PAGE: u32 = 60;

fn unbounded() -> StoreConfig {
    StoreConfig {
        max_messages: usize::MAX / 4,
        ..StoreConfig::default()
    }
}

fn page(origin: Origin<u32>, from: u32, to: u32, older: bool, newer: bool) -> Page<u32, String> {
    Page {
        origin,
        items: (from..to)
            .map(|n| (n, i64::from(n), Arc::new(String::from("сообщение"))))
            .collect(),
        has_older: older,
        has_newer: newer,
    }
}

/// Пользователь листает вверх `pages` страниц подряд; после каждой — выгрузка.
fn scroll_up(cfg: StoreConfig, pages: u32) -> Store {
    let mut s = Store::new(cfg);
    s.ingest(page(Origin::Latest, TOP - PAGE, TOP, true, false));
    let mut first = TOP - PAGE;
    for _ in 0..pages {
        let from = first.saturating_sub(PAGE);
        s.ingest(page(Origin::Before(first), from, first, from > 0, true));
        first = from;
        s.evict(&[from + PAGE / 2]);
    }
    s
}

fn scroll_up_bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("scroll_up");
    group.sample_size(20);
    for pages in [50u32, 200, 800] {
        for (name, cfg) in [("bounded", StoreConfig::default()), ("unbounded", unbounded())] {
            // Резидентные сообщения — главный показатель, печатаем один раз.
            eprintln!(
                "scroll_up/{name}/{pages}: в памяти {} сообщений",
                scroll_up(cfg, pages).total_len()
            );
            group.bench_with_input(BenchmarkId::new(name, pages), &pages, |b, &pages| {
                b.iter(|| black_box(scroll_up(cfg, pages)));
            });
        }
    }
    group.finish();
}

/// Одна страница `Before` при `n` уже загруженных сообщениях: растёт ли цена с историей.
fn ingest_page_bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("ingest_before_page");
    group.sample_size(30);
    for n in [120u32, 600, 3_000, 15_000] {
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, &n| {
            b.iter_batched(
                || {
                    let mut s = Store::new(unbounded());
                    s.ingest(page(Origin::Latest, TOP - n, TOP, true, false));
                    s
                },
                |mut s| {
                    let first = TOP - n;
                    s.ingest(page(Origin::Before(first), first - PAGE, first, true, true));
                    black_box(s)
                },
                BatchSize::LargeInput,
            );
        });
    }
    group.finish();
}

/// Стоимость самой выгрузки при превышении порога.
fn evict_bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("evict");
    group.sample_size(50);
    for n in [700u32, 3_000] {
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, &n| {
            b.iter_batched(
                || {
                    let mut s = Store::new(StoreConfig::default());
                    s.ingest(page(Origin::Latest, TOP - n, TOP, true, false));
                    s
                },
                |mut s| {
                    let evicted = s.evict(&[TOP - n / 2]);
                    black_box((s, evicted))
                },
                BatchSize::LargeInput,
            );
        });
    }
    group.finish();
}

/// Резкий перескок: страница `Around` в новом месте и выгрузка старого региона.
fn jump_bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("jump");
    group.sample_size(50);
    group.bench_function("around_and_evict", |b| {
        b.iter_batched(
            || scroll_up(StoreConfig::default(), 200),
            |mut s| {
                let target = 50_000;
                s.ingest(page(Origin::Around(target), target - 30, target + 30, true, true));
                let evicted = s.evict(&[target]);
                black_box((s, evicted))
            },
            BatchSize::LargeInput,
        );
    });
    group.finish();
}

criterion_group!(benches, scroll_up_bench, ingest_page_bench, evict_bench, jump_bench);
criterion_main!(benches);
