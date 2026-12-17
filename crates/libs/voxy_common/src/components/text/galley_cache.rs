//! Кэш текстовых раскладок (`Arc<Galley>`) по ключу сообщения.
//!
//! egui сам кэширует `Galley` по хэшу `LayoutJob`, но этого мало: на каждом кадре всё равно
//! собирается `LayoutJob` (копия строки), хэшируется за O(длина текста), а запись живёт ровно
//! один кадр без использования. Здесь раскладка привязана к ключу `K` (например, `MessageId`) и
//! его ревизии: попадание в кэш — это поиск в хэш-таблице и сравнение трёх чисел, без сборки
//! job и без единой аллокации.
//!
//! Запись для ключа действительна, пока не изменились:
//! - `rev` — ревизия содержимого (растёт при правке сообщения);
//! - `style_gen` — счётчик темы, шрифтов, «моего» handle и прочего, что влияет на вид;
//! - `pixels_per_point`.
//!
//! Ширина переноса округляется до пикселя (egui делает так же), на ключ хранится несколько
//! ширин (панели разной ширины делят одно сообщение). Память ограничена бюджетом по числу
//! вершин ([`Galley::num_vertices`]) с вытеснением давно не использованных раскладок.
//!
//! Метаданные `M` (например найденные `@mention`-спаны) кэшируются на ревизию ключа и
//! возвращаются вместе с раскладкой, чтобы их не приходилось пересчитывать на каждом кадре.

use std::hash::Hash;
use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Context, Galley};
use rustc_hash::FxHashMap;

/// Сколько разных ширин хранится на один ключ (панели разной ширины).
const MAX_WIDTHS_PER_KEY: usize = 4;

/// Счётчики для замеров и тестов.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GalleyStats {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub vertices: usize,
}

struct WidthEntry {
    px: u32,
    galley: Arc<Galley>,
    last_used: u64,
}

struct Slot<M> {
    rev: u32,
    style_gen: u32,
    ppp_bits: u32,
    meta: M,
    widths: Vec<WidthEntry>,
}

pub struct GalleyCache<K, M = ()> {
    slots: FxHashMap<K, Slot<M>>,
    /// Номер кадра: растёт в [`end_frame`](Self::end_frame), служит «часами» для LRU.
    frame: u64,
    budget_vertices: usize,
    stats: GalleyStats,
}

/// Ширина переноса → целое число пикселей (ключ). Бесконечность и NaN — `u32::MAX`.
#[inline]
pub fn quantize_width(width: f32) -> u32 {
    if width.is_finite() {
        width.round().clamp(0.0, (u32::MAX - 1) as f32) as u32
    } else {
        u32::MAX
    }
}

impl<K: Hash + Eq + Copy, M> GalleyCache<K, M> {
    /// Бюджет по умолчанию: ~600 тыс. вершин (порядка нескольких МиБ).
    pub const DEFAULT_BUDGET_VERTICES: usize = 600_000;

    pub fn new(budget_vertices: usize) -> Self {
        Self {
            slots: FxHashMap::default(),
            frame: 0,
            budget_vertices,
            stats: GalleyStats::default(),
        }
    }

    pub fn stats(&self) -> GalleyStats {
        self.stats
    }

    /// Сколько ключей в кэше.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Сообщение изменилось или выгружено из памяти: забыть все его раскладки.
    pub fn invalidate(&mut self, key: &K) {
        if let Some(slot) = self.slots.remove(key) {
            for w in slot.widths {
                self.stats.vertices = self.stats.vertices.saturating_sub(w.galley.num_vertices);
            }
        }
    }

    /// Оставить только ключи, для которых `keep` истинно (после выгрузки сообщений).
    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        let mut freed = 0usize;
        self.slots.retain(|k, slot| {
            let keep = keep(k);
            if !keep {
                freed += slot
                    .widths
                    .iter()
                    .map(|w| w.galley.num_vertices)
                    .sum::<usize>();
            }
            keep
        });
        self.stats.vertices = self.stats.vertices.saturating_sub(freed);
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.stats.vertices = 0;
    }

    /// Конец кадра: двигает «часы» и, если превышен бюджет, вытесняет самые давние раскладки
    /// (до 80% бюджета, чтобы не срабатывать каждый кадр). В обычном кадре — O(1).
    pub fn end_frame(&mut self) {
        self.frame += 1;
        if self.stats.vertices <= self.budget_vertices {
            return;
        }
        let target = self.budget_vertices / 5 * 4;
        let mut all: Vec<(u64, K, u32, usize)> = self
            .slots
            .iter()
            .flat_map(|(k, s)| {
                s.widths
                    .iter()
                    .map(move |w| (w.last_used, *k, w.px, w.galley.num_vertices))
            })
            .collect();
        all.sort_unstable_by_key(|e| e.0);
        for (_, key, px, vertices) in all {
            if self.stats.vertices <= target {
                break;
            }
            if let Some(slot) = self.slots.get_mut(&key) {
                slot.widths.retain(|w| w.px != px);
                if slot.widths.is_empty() {
                    self.slots.remove(&key);
                }
                self.stats.vertices = self.stats.vertices.saturating_sub(vertices);
                self.stats.evictions += 1;
            }
        }
    }
}

impl<K: Hash + Eq + Copy> GalleyCache<K, ()> {
    /// Раскладка сообщения. `build(wrap_px)` вызывается только при промахе и должна собрать
    /// `LayoutJob` с переносом на `wrap_px` (для бесконечной ширины придёт `f32::INFINITY`).
    pub fn get_or_layout(
        &mut self,
        ctx: &Context,
        key: K,
        rev: u32,
        style_gen: u32,
        wrap_width: f32,
        build: impl FnOnce(f32) -> LayoutJob,
    ) -> Arc<Galley> {
        let (galley, ()) = self.get_or_layout_with_meta(
            ctx,
            key,
            rev,
            style_gen,
            wrap_width,
            || (),
            |wrap, ()| build(wrap),
        );
        galley
    }
}

impl<K: Hash + Eq + Copy, M: Clone + Default> GalleyCache<K, M> {
    /// Раскладка сообщения вместе с кэшированными метаданными (например, `Option<Arc<[MentionSpan]>>`),
    /// которые пересчитываются только при новой ревизии `rev` или первом обращении к ключу.
    pub fn get_or_layout_with_meta(
        &mut self,
        ctx: &Context,
        key: K,
        rev: u32,
        style_gen: u32,
        wrap_width: f32,
        build_meta: impl FnOnce() -> M,
        build_job: impl FnOnce(f32, &M) -> LayoutJob,
    ) -> (Arc<Galley>, M) {
        let ppp_bits = ctx.pixels_per_point().to_bits();
        let px = quantize_width(wrap_width);

        let mut is_new = false;
        let slot = self.slots.entry(key).or_insert_with(|| {
            is_new = true;
            Slot {
                rev,
                style_gen,
                ppp_bits,
                meta: M::default(),
                widths: Vec::new(),
            }
        });

        let rev_changed = is_new || slot.rev != rev;
        if rev_changed {
            slot.meta = build_meta();
        }

        if rev_changed || slot.style_gen != style_gen || slot.ppp_bits != ppp_bits {
            for w in slot.widths.drain(..) {
                self.stats.vertices = self.stats.vertices.saturating_sub(w.galley.num_vertices);
            }
            slot.rev = rev;
            slot.style_gen = style_gen;
            slot.ppp_bits = ppp_bits;
        }

        if let Some(w) = slot.widths.iter_mut().find(|w| w.px == px) {
            w.last_used = self.frame;
            self.stats.hits += 1;
            return (Arc::clone(&w.galley), slot.meta.clone());
        }

        let wrap = if px == u32::MAX {
            f32::INFINITY
        } else {
            px as f32
        };
        let galley = ctx.fonts_mut(|f| f.layout_job(build_job(wrap, &slot.meta)));
        self.stats.misses += 1;

        if slot.widths.len() >= MAX_WIDTHS_PER_KEY
            && let Some(oldest) = slot
                .widths
                .iter()
                .enumerate()
                .min_by_key(|(_, w)| w.last_used)
                .map(|(i, _)| i)
        {
            let gone = slot.widths.swap_remove(oldest);
            self.stats.vertices = self.stats.vertices.saturating_sub(gone.galley.num_vertices);
            self.stats.evictions += 1;
        }
        self.stats.vertices += galley.num_vertices;
        slot.widths.push(WidthEntry {
            px,
            galley: Arc::clone(&galley),
            last_used: self.frame,
        });
        (galley, slot.meta.clone())
    }
}

impl<K: Hash + Eq + Copy, M> Default for GalleyCache<K, M> {
    fn default() -> Self {
        Self::new(Self::DEFAULT_BUDGET_VERTICES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, FontId, TextFormat};
    use std::cell::Cell;

    fn job(text: &str, wrap: f32) -> LayoutJob {
        let mut job = LayoutJob::single_section(
            text.to_owned(),
            TextFormat {
                font_id: FontId::proportional(13.0),
                color: Color32::WHITE,
                ..Default::default()
            },
        );
        job.wrap.max_width = wrap;
        job
    }

    /// Выполнить `f` внутри прохода egui (шрифты доступны только внутри него).
    fn in_pass(ctx: &Context, f: impl FnOnce(&Context)) {
        let mut f = Some(f);
        let out = ctx.run_ui(Default::default(), |ui| {
            if let Some(f) = f.take() {
                f(ui.ctx());
            }
        });
        out.drop_without_applying_deltas();
    }

    fn measure_allocs<F: FnOnce()>(f: F) -> Option<(u64, u64)> {
        // Счётчик подключён только там, где зарегистрирован `CountingAllocator`.
        let probe = lib_utils::alloc::tracker::measure_allocs(|| {
            std::hint::black_box(Box::new(1u64));
        });
        if probe.0 == 0 {
            eprintln!(
                "счётчик аллокаций не подключён в этом тестовом бинарнике — проверка пропущена"
            );
            f();
            return None;
        }
        Some(lib_utils::alloc::tracker::measure_allocs(f))
    }

    #[test]
    fn hit_returns_the_same_galley_and_builds_once() {
        let ctx = Context::default();
        let mut cache = GalleyCache::<u32>::default();
        let builds = Cell::new(0);
        in_pass(&ctx, |ctx| {
            let mut get = || {
                cache.get_or_layout(ctx, 1, 0, 0, 300.0, |w| {
                    builds.set(builds.get() + 1);
                    job("привет, мир", w)
                })
            };
            let a = get();
            let b = get();
            assert!(Arc::ptr_eq(&a, &b));
        });
        assert_eq!(builds.get(), 1);
        assert_eq!((cache.stats().hits, cache.stats().misses), (1, 1));
    }

    #[test]
    fn rev_style_and_ppp_changes_rebuild() {
        let ctx = Context::default();
        let mut cache = GalleyCache::<u32>::default();
        in_pass(&ctx, |ctx| {
            let a = cache.get_or_layout(ctx, 1, 0, 0, 300.0, |w| job("a", w));
            let same = cache.get_or_layout(ctx, 1, 0, 0, 300.0, |w| job("a", w));
            assert!(Arc::ptr_eq(&a, &same));
            let edited = cache.get_or_layout(ctx, 1, 1, 0, 300.0, |w| job("b", w));
            assert!(!Arc::ptr_eq(&a, &edited), "новая ревизия — новая раскладка");
            // Идентичный job egui отдаст из собственного кэша тем же `Arc`, поэтому смену темы
            // проверяем по тому, что наш builder вызван.
            let built = Cell::new(false);
            cache.get_or_layout(ctx, 1, 1, 1, 300.0, |w| {
                built.set(true);
                job("b", w)
            });
            assert!(built.get(), "новая тема — новая раскладка");
        });
        ctx.set_pixels_per_point(2.0);
        let mut rebuilt = false;
        in_pass(&ctx, |ctx| {
            cache.get_or_layout(ctx, 1, 1, 1, 300.0, |w| {
                rebuilt = true;
                job("b", w)
            });
        });
        assert!(rebuilt, "смена pixels_per_point сбрасывает раскладку");
    }

    #[test]
    fn widths_are_separate_entries_but_subpixel_jitter_shares_one() {
        let ctx = Context::default();
        let mut cache = GalleyCache::<u32>::default();
        in_pass(&ctx, |ctx| {
            let a = cache.get_or_layout(ctx, 1, 0, 0, 200.2, |w| job("один и тот же текст", w));
            let b = cache.get_or_layout(ctx, 1, 0, 0, 199.8, |w| job("один и тот же текст", w));
            assert!(Arc::ptr_eq(&a, &b), "200.2 и 199.8 — один пиксель");
            let narrow = cache.get_or_layout(ctx, 1, 0, 0, 80.0, |w| job("один и тот же текст", w));
            assert!(!Arc::ptr_eq(&a, &narrow));
            let again = cache.get_or_layout(ctx, 1, 0, 0, 200.0, |w| job("один и тот же текст", w));
            assert!(Arc::ptr_eq(&a, &again), "первая ширина не потеряна");
        });
    }

    #[test]
    fn builder_receives_the_quantized_wrap_width() {
        let ctx = Context::default();
        let mut cache = GalleyCache::<u32>::default();
        let seen = Cell::new(0.0f32);
        in_pass(&ctx, |ctx| {
            cache.get_or_layout(ctx, 1, 0, 0, 123.6, |w| {
                seen.set(w);
                job("x", w)
            });
            cache.get_or_layout(ctx, 2, 0, 0, f32::INFINITY, |w| {
                assert!(w.is_infinite());
                job("x", w)
            });
        });
        assert_eq!(seen.get(), 124.0);
    }

    #[test]
    fn invalidate_and_retain_forget_keys_and_release_vertices() {
        let ctx = Context::default();
        let mut cache = GalleyCache::<u32>::default();
        in_pass(&ctx, |ctx| {
            for k in 0..5 {
                cache.get_or_layout(ctx, k, 0, 0, 300.0, |w| job("сообщение номер", w));
            }
        });
        assert_eq!(cache.len(), 5);
        let total = cache.stats().vertices;
        assert!(total > 0);
        cache.invalidate(&2);
        assert_eq!(cache.len(), 4);
        assert!(cache.stats().vertices < total);
        cache.retain(|k| *k < 2);
        assert_eq!(cache.len(), 2);
        cache.clear();
        assert_eq!((cache.len(), cache.stats().vertices), (0, 0));
    }

    #[test]
    fn budget_evicts_least_recently_used_widths_at_end_of_frame() {
        let ctx = Context::default();
        let mut cache = GalleyCache::<u32>::new(1);
        in_pass(&ctx, |ctx| {
            cache.get_or_layout(ctx, 1, 0, 0, 300.0, |w| job("старое сообщение", w));
            cache.end_frame();
            cache.get_or_layout(ctx, 2, 0, 0, 300.0, |w| job("свежее сообщение", w));
        });
        // Бюджет 1 вершина: после конца кадра остаётся не больше 80% бюджета, то есть ничего,
        // но порядок вытеснения — от самых старых.
        cache.end_frame();
        assert!(cache.stats().evictions >= 1);
        assert!(cache.stats().vertices <= 1);
    }

    #[test]
    fn per_key_width_count_is_bounded() {
        let ctx = Context::default();
        let mut cache = GalleyCache::<u32>::default();
        in_pass(&ctx, |ctx| {
            for w in [100.0, 150.0, 200.0, 250.0, 300.0, 350.0] {
                cache.get_or_layout(ctx, 1, 0, 0, w, |w| job("текст", w));
                cache.end_frame();
            }
        });
        assert!(cache.stats().evictions >= 2);
    }

    #[test]
    fn hit_path_does_not_allocate() {
        let ctx = Context::default();
        let mut cache = GalleyCache::<u32>::default();
        in_pass(&ctx, |ctx| {
            cache.get_or_layout(ctx, 7, 3, 1, 320.0, |w| job("прогрев кэша", w));
        });
        in_pass(&ctx, |ctx| {
            let result = measure_allocs(|| {
                let g = cache.get_or_layout(ctx, 7, 3, 1, 320.0, |_| unreachable!("попадание"));
                std::hint::black_box(g);
            });
            if let Some((allocs, bytes)) = result {
                assert_eq!(
                    (allocs, bytes),
                    (0, 0),
                    "попадание в кэш не должно аллоцировать"
                );
            }
        });
    }
}
