//! `@mention` внутри сообщения как единый текст.
//!
//! Раньше сообщение с упоминанием разбивалось на отдельный `Label` на каждое слово: терялись
//! переносы строк и двойные пробелы, выделение и копирование шли по словам, а на каждом кадре
//! выполнялись `to_string()` и `to_lowercase()`. Теперь сообщение — один `LayoutJob` с
//! секциями, а упоминания находятся один раз на ревизию текста ([`find_mentions`]) и ищутся
//! по раскладке ([`span_at`], [`span_rects`]).
//!
//! Правило токена сохранено: слово (по пробелам) начинается с `@` и длиннее одного байта;
//! «чистый» handle — слово без хвостовой пунктуации. Раскрашивается слово целиком, как и раньше.

use std::ops::Range;

use egui::epaint::text::cursor::CCursor;
use egui::text::LayoutJob;
use egui::{Galley, Rect, TextFormat, Vec2, pos2};

/// Найденное упоминание. Диапазоны хранятся в байтах (для среза строки) и в символах
/// (для `CCursor` раскладки).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionSpan {
    /// Слово целиком (вместе с хвостовой пунктуацией).
    pub bytes: Range<usize>,
    /// То же в символах.
    pub chars: Range<usize>,
    /// «Чистый» handle (с ведущим `@`, без хвостовой пунктуации), в байтах.
    pub handle: Range<usize>,
}

impl MentionSpan {
    pub fn handle_str<'a>(&self, text: &'a str) -> &'a str {
        &text[self.handle.clone()]
    }
}

#[inline]
fn is_mention_word(word: &str) -> bool {
    word.starts_with('@') && word.len() > 1
}

/// Есть ли в тексте хотя бы одно упоминание (без аллокаций).
pub fn has_mention(text: &str) -> bool {
    text.split_whitespace().any(is_mention_word)
}

/// Найти все упоминания. Аллоцирует вектор — вызывать на промахе кэша, а не каждый кадр.
pub fn find_mentions(text: &str) -> Vec<MentionSpan> {
    let mut spans = Vec::new();
    let mut prev_byte = 0usize;
    let mut chars_before = 0usize;
    for word in text.split_whitespace() {
        // Слово — срез `text`, поэтому смещение считается по адресам без `unsafe`.
        let start = word.as_ptr() as usize - text.as_ptr() as usize;
        let end = start + word.len();
        chars_before += text[prev_byte..start].chars().count();
        let word_chars = word.chars().count();
        if is_mention_word(word) {
            let clean = word.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '@');
            spans.push(MentionSpan {
                bytes: start..end,
                chars: chars_before..chars_before + word_chars,
                handle: start..start + clean.len(),
            });
        }
        chars_before += word_chars;
        prev_byte = end;
    }
    spans
}

/// `a` в нижнем регистре равно `b_lower`? Без аллокаций (`to_lowercase()` создавал `String`).
#[inline]
fn eq_lowercase(a: &str, b_lower: &str) -> bool {
    a.chars().flat_map(char::to_lowercase).eq(b_lower.chars())
}

/// Это упоминание «меня»: `@me` или мой handle. `handle` — с ведущим `@`, `my_handle_lower` —
/// уже приведённый к нижнему регистру handle без `@`.
pub fn is_me(handle: &str, my_handle_lower: &str) -> bool {
    let name = handle.trim_start_matches('@');
    eq_lowercase(name, "me") || eq_lowercase(name, my_handle_lower)
}

/// Это буквальное `@me` (в любом регистре).
pub fn is_literal_me(handle: &str) -> bool {
    eq_lowercase(handle.trim_start_matches('@'), "me")
}

/// Форматы текста сообщения.
#[derive(Clone, Debug)]
pub struct MentionStyle {
    pub plain: TextFormat,
    /// Упоминание меня.
    pub me: TextFormat,
    /// Упоминание другого пользователя.
    pub other: TextFormat,
}

/// Собрать единый `LayoutJob`: обычный текст и упоминания секциями. Исходная строка сохраняется
/// как есть (переносы строк и пробелы не теряются).
pub fn build_job(
    text: &str,
    spans: &[MentionSpan],
    style: &MentionStyle,
    my_handle_lower: &str,
    wrap_width: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.text.reserve(text.len());
    job.sections.reserve(spans.len() * 2 + 1);
    job.wrap.max_width = wrap_width;
    let mut cursor = 0usize;
    for span in spans {
        if span.bytes.start > cursor {
            job.append(&text[cursor..span.bytes.start], 0.0, style.plain.clone());
        }
        let format = if is_me(span.handle_str(text), my_handle_lower) {
            &style.me
        } else {
            &style.other
        };
        job.append(&text[span.bytes.clone()], 0.0, format.clone());
        cursor = span.bytes.end;
    }
    if cursor < text.len() {
        job.append(&text[cursor..], 0.0, style.plain.clone());
    }
    job
}

/// Какое упоминание под точкой `pos` (в координатах раскладки, от её левого верхнего угла).
/// `None`, если указатель вне текста или над обычным словом.
pub fn span_at(galley: &Galley, spans: &[MentionSpan], pos: Vec2) -> Option<usize> {
    if spans.is_empty() {
        return None;
    }
    let cursor = galley.cursor_from_pos(pos);
    let idx: usize = cursor.index.into();
    let candidate = spans.partition_point(|s| s.chars.start <= idx).checked_sub(1)?;
    let span = &spans[candidate];
    if idx >= span.chars.end {
        return None;
    }
    // `cursor_from_pos` всегда возвращает ближайший курсор, даже если указатель далеко от
    // строки — отсекаем по вертикали и по краю текста строки.
    let at = galley.pos_from_cursor(cursor);
    let inside_row = pos.y >= at.min.y - 1.0 && pos.y <= at.max.y + 1.0;
    let left_ok = pos.x >= at.min.x - span_row_start_slack();
    inside_row.then_some(candidate).filter(|_| left_ok)
}

#[inline]
fn span_row_start_slack() -> f32 {
    // Курсор у начала строки: допускаем указатель чуть левее первого символа.
    2.0
}

/// Прямоугольники упоминания в координатах раскладки (для подсветки при наведении):
/// один на строку, максимум два (первая и последняя строка при переносе).
pub fn span_rects(galley: &Galley, span: &MentionSpan) -> Vec<Rect> {
    let start = galley.pos_from_cursor(CCursor::new(span.chars.start));
    let end = galley.pos_from_cursor(CCursor::new(span.chars.end));
    if (start.min.y - end.min.y).abs() < 1.0 {
        return vec![Rect::from_min_max(
            start.min,
            pos2(end.min.x.max(start.min.x), start.max.y),
        )];
    }
    vec![
        Rect::from_min_max(start.min, pos2(galley.rect.max.x, start.max.y)),
        Rect::from_min_max(pos2(galley.rect.min.x, end.min.y), pos2(end.min.x, end.max.y)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Context, FontId};

    fn texts<'a>(text: &'a str, spans: &[MentionSpan]) -> Vec<&'a str> {
        spans.iter().map(|s| &text[s.bytes.clone()]).collect()
    }

    fn handles<'a>(text: &'a str, spans: &[MentionSpan]) -> Vec<&'a str> {
        spans.iter().map(|s| s.handle_str(text)).collect()
    }

    #[test]
    fn finds_mentions_and_trims_trailing_punctuation_from_the_handle_only() {
        let text = "привет @bob, как дела? @Alice_1! и @me.";
        let spans = find_mentions(text);
        assert_eq!(texts(text, &spans), ["@bob,", "@Alice_1!", "@me."]);
        assert_eq!(handles(text, &spans), ["@bob", "@Alice_1", "@me"]);
    }

    #[test]
    fn a_lone_at_sign_and_inner_at_are_not_mentions() {
        for text in ["@ привет", "почта a@b.c", "", "   ", "@"] {
            assert!(find_mentions(text).is_empty(), "{text:?}");
            assert!(!has_mention(text), "{text:?}");
        }
        assert!(has_mention("эй @x"));
    }

    #[test]
    fn char_ranges_match_byte_ranges_for_multibyte_text() {
        let text = "Привет 🙂  мир @юзер, ok";
        let spans = find_mentions(text);
        assert_eq!(spans.len(), 1);
        let s = &spans[0];
        let by_chars: String = text.chars().skip(s.chars.start).take(s.chars.len()).collect();
        assert_eq!(by_chars, &text[s.bytes.clone()]);
        assert_eq!(by_chars, "@юзер,");
    }

    #[test]
    fn newlines_and_spacing_survive_in_the_job() {
        let text = "первая строка\n@bob  вторая   строка";
        let spans = find_mentions(text);
        let style = style();
        let job = build_job(text, &spans, &style, "me", 300.0);
        assert_eq!(job.text, text, "исходная строка не теряет переносов и пробелов");
        // Секции подряд покрывают весь текст без дыр.
        let mut at = 0;
        for s in &job.sections {
            assert_eq!(usize::from(s.byte_range.start), at);
            at = s.byte_range.end.into();
        }
        assert_eq!(at, text.len());
    }

    fn style() -> MentionStyle {
        let base = |color| TextFormat {
            font_id: FontId::proportional(13.0),
            color,
            ..Default::default()
        };
        MentionStyle {
            plain: base(Color32::WHITE),
            me: base(Color32::GREEN),
            other: base(Color32::LIGHT_BLUE),
        }
    }

    #[test]
    fn me_detection_matches_the_old_to_lowercase_behaviour() {
        for (handle, mine, want) in [
            ("@me", "bob", true),
            ("@ME", "bob", true),
            ("@Bob", "bob", true),
            ("@БОБ", "боб", true),
            ("@alice", "bob", false),
            ("@alice", "", false),
        ] {
            let old = {
                let low = handle.trim_start_matches('@').to_lowercase();
                low == "me" || low == mine
            };
            assert_eq!(old, want, "эталонная логика для {handle}");
            assert_eq!(is_me(handle, mine), want, "{handle} / {mine}");
        }
    }

    #[test]
    fn mentions_get_their_own_colours_in_the_job() {
        let text = "hi @me and @bob";
        let spans = find_mentions(text);
        let job = build_job(text, &spans, &style(), "alice", 200.0);
        let colour_of = |needle: &str| {
            job.sections
                .iter()
                .find(|s| {
                    &job.text[usize::from(s.byte_range.start)..usize::from(s.byte_range.end)] == needle
                })
                .map(|s| s.format.color)
        };
        assert_eq!(colour_of("@me"), Some(Color32::GREEN));
        assert_eq!(colour_of("@bob"), Some(Color32::LIGHT_BLUE));
        assert_eq!(colour_of("hi "), Some(Color32::WHITE));
    }

    fn with_galley(text: &str, wrap: f32, f: impl FnOnce(&Galley, &[MentionSpan])) {
        let ctx = Context::default();
        let spans = find_mentions(text);
        let mut f = Some(f);
        let out = ctx.run_ui(Default::default(), |ui| {
            let job = build_job(text, &spans, &style(), "alice", wrap);
            let galley = ui.ctx().fonts_mut(|fonts| fonts.layout_job(job));
            if let Some(f) = f.take() {
                f(&galley, &spans);
            }
        });
        out.drop_without_applying_deltas();
    }

    #[test]
    fn hit_test_finds_the_mention_under_the_pointer_only() {
        with_galley("hello @bob, world", 400.0, |galley, spans| {
            let on = |char_idx: usize| {
                let r = galley.pos_from_cursor(CCursor::new(char_idx));
                span_at(galley, spans, Vec2::new(r.center().x + 1.0, r.center().y))
            };
            assert_eq!(on(7), Some(0), "внутри @bob");
            assert_eq!(on(2), None, "над обычным словом");
            // Далеко справа от конца строки и ниже текста — не попадание.
            assert_eq!(span_at(galley, spans, Vec2::new(5000.0, 5.0)), None);
            assert_eq!(span_at(galley, spans, Vec2::new(30.0, 900.0)), None);
        });
    }

    #[test]
    fn hit_test_without_mentions_is_always_none() {
        with_galley("просто текст", 400.0, |galley, spans| {
            assert!(spans.is_empty());
            assert_eq!(span_at(galley, spans, Vec2::new(10.0, 5.0)), None);
        });
    }

    #[test]
    fn span_rect_covers_the_mention_on_one_row() {
        with_galley("hello @bob world", 400.0, |galley, spans| {
            let rects = span_rects(galley, &spans[0]);
            assert_eq!(rects.len(), 1);
            let r = rects[0];
            let word_start = galley.pos_from_cursor(CCursor::new(6)).min.x;
            let word_end = galley.pos_from_cursor(CCursor::new(10)).min.x;
            assert!((r.min.x - word_start).abs() < 0.5 && (r.max.x - word_end).abs() < 0.5);
            assert!(r.height() > 5.0);
        });
    }

    #[test]
    fn a_wrapped_mention_gets_one_rect_per_row() {
        with_galley("aaaa bbbb cccc @verylongmentionhandle tail", 90.0, |galley, spans| {
            let rects = span_rects(galley, &spans[0]);
            assert!(!rects.is_empty() && rects.len() <= 2);
            for r in rects {
                assert!(r.width() >= 0.0 && r.height() > 0.0);
            }
        });
    }
}
