//! Кэш раскладки коротких статичных подписей (заголовки строк, время, бейджи).
//!
//! `Painter::text` / `layout_no_wrap` в egui принимают `String` и собирают `LayoutJob`
//! (`String` + `Vec<LayoutSection>`), то есть аллоцируют на каждый вызов, даже если
//! раскладка уже лежит в кэше egui. Здесь поиск идёт по `&str` и хэшу: попадание в кэш не
//! аллоцирует вовсе (только `Arc::clone`). Раскладка делается с `Color32::PLACEHOLDER`,
//! цвет подставляется при рисовании, поэтому он не входит в ключ.
//!
//! Кэш живёт в `thread_local`: UI однопоточный, протаскивать его через все сигнатуры не нужно.

use egui::text::LayoutJob;
use egui::{Align2, Color32, Context, FontId, Galley, Painter, Pos2, Rect};
use rustc_hash::{FxHashMap, FxHasher};
use std::cell::RefCell;
use std::fmt::Display;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Предел записей: при превышении выбрасываются давно не использованные.
const MAX_ENTRIES: usize = 1024;
/// Запись, не использованная столько обращений подряд, считается устаревшей.
const STALE_AFTER: u64 = 4096;

struct Entry {
    galley: Arc<Galley>,
    used: u64,
}

#[derive(Default)]
struct LabelCache {
    map: FxHashMap<u64, Entry>,
    tick: u64,
}

thread_local! {
    static CACHE: RefCell<LabelCache> = RefCell::new(LabelCache::default());
}

#[derive(Clone, Copy, Hash)]
enum Mode {
    /// Одна строка без переноса.
    NoWrap,
    /// Одна строка, обрезается по ширине (без многоточия).
    Truncate,
}

fn lookup(
    ctx: &Context,
    text: &str,
    font: &FontId,
    max_width: f32,
    mode: Mode,
) -> Arc<Galley> {
    let ppp = ctx.pixels_per_point().to_bits();
    // Размер атласа входит в ключ: при его росте/сбросе старые раскладки больше не годятся.
    let atlas = ctx.fonts_mut(|f| f.font_image_size());
    let mut hasher = FxHasher::default();
    text.hash(&mut hasher);
    font.hash(&mut hasher);
    max_width.to_bits().hash(&mut hasher);
    mode.hash(&mut hasher);
    ppp.hash(&mut hasher);
    atlas.hash(&mut hasher);
    let key = hasher.finish();

    CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        cache.tick += 1;
        let tick = cache.tick;
        if let Some(entry) = cache.map.get_mut(&key)
            && entry.galley.text() == text
        {
            entry.used = tick;
            return Arc::clone(&entry.galley);
        }

        let mut job =
            LayoutJob::simple_singleline(text.to_owned(), font.clone(), Color32::PLACEHOLDER);
        if matches!(mode, Mode::Truncate) {
            job.wrap.max_width = max_width;
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
        }
        let galley = ctx.fonts_mut(|f| f.layout_job(job));

        if cache.map.len() >= MAX_ENTRIES {
            cache.map.retain(|_, e| e.used + STALE_AFTER > tick);
            if cache.map.len() >= MAX_ENTRIES {
                cache.map.clear();
            }
        }
        cache.map.insert(
            key,
            Entry {
                galley: Arc::clone(&galley),
                used: tick,
            },
        );
        galley
    })
}

/// Раскладка строки без переноса (аналог `Painter::layout_no_wrap`). Цвет — `PLACEHOLDER`:
/// передавайте галлею в `Painter::galley(pos, galley, color)`.
pub fn label_galley(ctx: &Context, text: &str, font: &FontId) -> Arc<Galley> {
    lookup(ctx, text, font, f32::INFINITY, Mode::NoWrap)
}

/// Раскладка одной строки, обрезаемой по `max_width` (превью последнего сообщения).
pub fn label_galley_truncated(
    ctx: &Context,
    text: &str,
    font: &FontId,
    max_width: f32,
) -> Arc<Galley> {
    // Ширина идёт в ключ: без округления плавное изменение ширины панели плодит записи.
    lookup(ctx, text, font, max_width.floor().max(1.0), Mode::Truncate)
}

/// Аналог `Painter::text` без аллокаций при попадании в кэш.
pub fn paint_text(
    painter: &Painter,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    let galley = label_galley(painter.ctx(), text, &font);
    let rect = anchor.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// То же для значения, которое форматируется в стековый буфер (числа, счётчики).
pub fn paint_display(
    painter: &Painter,
    pos: Pos2,
    anchor: Align2,
    value: impl Display,
    font: FontId,
    color: Color32,
) -> Rect {
    let mut buf = crate::str::StackStr::<32>::new();
    let _ = std::fmt::Write::write_fmt(&mut buf, format_args!("{value}"));
    paint_text(painter, pos, anchor, buf.as_str(), font, color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_returns_the_same_galley_without_relayout() {
        let ctx = Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            let font = FontId::proportional(13.0);
            let a = label_galley(ui.ctx(), "привет", &font);
            let b = label_galley(ui.ctx(), "привет", &font);
            assert!(Arc::ptr_eq(&a, &b));
            let c = label_galley(ui.ctx(), "пока", &font);
            assert!(!Arc::ptr_eq(&a, &c));
            assert_eq!(c.text(), "пока");
        });
    }

    #[test]
    fn truncated_and_plain_do_not_collide() {
        let ctx = Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            let font = FontId::proportional(13.0);
            let long = "очень длинная строка превью последнего сообщения в чате";
            let a = label_galley(ui.ctx(), long, &font);
            let b = label_galley_truncated(ui.ctx(), long, &font, 40.0);
            assert!(b.size().x < a.size().x);
        });
    }

    #[test]
    fn display_values_are_formatted_on_the_stack() {
        let mut buf = crate::str::StackStr::<32>::new();
        let _ = std::fmt::Write::write_fmt(&mut buf, format_args!("{}", 99u32));
        assert_eq!(buf.as_str(), "99");
    }
}
