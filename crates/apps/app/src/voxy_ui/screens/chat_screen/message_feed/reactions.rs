use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::data::types::ReactionKind;
use crate::voxy_ui::theme::VoxyTheme;
use egui::text::LayoutJob;
use egui::{
    Color32, CornerRadius, CursorIcon, FontId, Frame, Margin, RichText, ScrollArea, Sense, Stroke,
    TextFormat, Ui, Vec2,
};
use std::fmt::Write;
use voxy_common::components::text::GalleyCache;
use voxy_common::str::StackStr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReactionVisual {
    pub icon: Option<VoxyIcon>,
    pub accent: Color32,
}

impl ReactionKind {
    pub fn visual(self, theme: &VoxyTheme) -> ReactionVisual {
        use crate::voxy_ui::components::icons::VoxyIcon::*;
        let icon = match self {
            ReactionKind::Like => Some(ThumbUp),
            ReactionKind::Heart => Some(Heart),
            ReactionKind::Fire => Some(Flame),
            ReactionKind::Laugh => Some(SmilePlus),
            ReactionKind::Rocket => Some(Rocket),
            _ => None,
        };
        let accent = match self {
            ReactionKind::Like => theme.accent,
            ReactionKind::Heart => Color32::from_rgb(0xCF, 0x5C, 0x5C),
            ReactionKind::Fire => Color32::from_rgb(0xE4, 0xA1, 0x08),
            ReactionKind::Laugh => Color32::from_rgb(0xE4, 0xA1, 0x08),
            ReactionKind::Rocket => Color32::from_rgb(0x04, 0x64, 0xC8),
            _ => theme.accent,
        };
        ReactionVisual { icon, accent }
    }
}

/// Колонок в панели выбора реакции.
pub const REACTION_COLUMNS: usize = 7;
/// Рядов, видимых без прокрутки (остальные — внутри панели).
pub const REACTION_VISIBLE_ROWS: usize = 4;
const CELL: Vec2 = Vec2::new(34.0, 30.0);
const GAP: f32 = 2.0;
const GLYPH_SIZE: f32 = 18.0;

/// Реакция в ячейке сетки (`None` — пустая ячейка в последнем неполном ряду).
pub fn reaction_at(row: usize, col: usize) -> Option<ReactionKind> {
    if col >= REACTION_COLUMNS {
        return None;
    }
    ReactionKind::ALL.get(row * REACTION_COLUMNS + col).copied()
}

/// Количество рядов сетки.
pub fn reaction_rows() -> usize {
    ReactionKind::ALL.len().div_ceil(REACTION_COLUMNS)
}

/// Панель выбора реакции: сетка 7 × N, видно 4 ряда, остальные прокручиваются внутри. Раскладки
/// эмодзи кэшируются, поэтому кадр с открытой панелью не пересобирает текст.
#[derive(Default)]
pub struct ReactionsPanel {
    glyphs: GalleyCache<ReactionKind>,
}

impl std::fmt::Debug for ReactionsPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReactionsPanel")
            .field("glyphs", &self.glyphs.len())
            .finish()
    }
}

impl ReactionsPanel {
    /// Нарисовать панель. `mine(kind)` — поставлена ли реакция мной (подсвечивается).
    /// Возвращает выбранную реакцию.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &VoxyTheme,
        mine: impl Fn(ReactionKind) -> bool,
    ) -> Option<ReactionKind> {
        voxy_common::alloc_scope!("feed::reactions_panel");
        let mut picked = None;
        let grid_w = REACTION_COLUMNS as f32 * CELL.x + (REACTION_COLUMNS - 1) as f32 * GAP;
        let visible_h = REACTION_VISIBLE_ROWS as f32 * (CELL.y + GAP) - GAP;
        Frame::new()
            .fill(theme.bg_card)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(grid_w);
                ui.spacing_mut().item_spacing = Vec2::splat(GAP);
                ScrollArea::vertical()
                    .id_salt("reactions_grid")
                    .max_height(visible_h)
                    .auto_shrink([false, true])
                    .show_rows(ui, CELL.y, reaction_rows(), |ui, rows| {
                        for row in rows {
                            ui.horizontal(|ui| {
                                for col in 0..REACTION_COLUMNS {
                                    let Some(kind) = reaction_at(row, col) else {
                                        ui.allocate_space(CELL);
                                        continue;
                                    };
                                    if self.cell(ui, theme, kind, mine(kind)) {
                                        picked = Some(kind);
                                    }
                                }
                            });
                        }
                    });
            });
        self.glyphs.end_frame();
        picked
    }

    fn cell(&mut self, ui: &mut Ui, theme: &VoxyTheme, kind: ReactionKind, mine: bool) -> bool {
        let (rect, response) = ui.allocate_exact_size(CELL, Sense::click());
        if !ui.is_rect_visible(rect) {
            return response.clicked();
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(rect, CornerRadius::same(6), theme.bg_hover);
        }
        if mine {
            ui.painter().rect_filled(
                rect.shrink(2.0),
                CornerRadius::same(6),
                kind.visual(theme).accent.linear_multiply(0.3),
            );
        }
        let galley = self
            .glyphs
            .get_or_layout(ui.ctx(), kind, 0, 0, f32::INFINITY, |_| {
                LayoutJob::single_section(
                    kind.emoji().to_owned(),
                    TextFormat {
                        font_id: FontId::proportional(GLYPH_SIZE),
                        color: Color32::WHITE,
                        ..Default::default()
                    },
                )
            });
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, Color32::WHITE);
        response.clicked()
    }
}

/// Высота нижней строки пузыря (реакции + время). Совпадает с высотой пилюли реакции, поэтому
/// первая поставленная реакция не меняет высоту сообщения и не дёргает прокрутку.
pub fn reaction_row_height(ui: &Ui) -> f32 {
    // Внутренняя `horizontal` пилюли занимает `interact_size.y`, плюс вертикальные поля
    // `Margin::symmetric(7, 2)` (2 + 2) и обводка (по 1 с каждой стороны).
    ui.spacing().interact_size.y + 4.0 + 2.0
}

/// Рисует плашку реакции. При `interactive == false` не вешает `Sense::click()` и не
/// регистрирует хитбокс в `egui` — возвращает `false`.
pub fn draw_reaction_pill(
    ui: &mut Ui,
    kind: ReactionKind,
    count: u32,
    mine: bool,
    is_own: bool,
    theme: &VoxyTheme,
    interactive: bool,
) -> bool {
    let ReactionVisual {
        icon,
        accent: accent_c,
    } = kind.visual(theme);
    let bg = if mine {
        accent_c.linear_multiply(0.22)
    } else if is_own {
        theme.bg_element
    } else {
        theme.bg_card
    };
    let stroke_col = if mine { accent_c } else { theme.border_subtle };
    let inner = Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, stroke_col))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                match icon {
                    Some(icon) => {
                        let (_, ir) = ui.allocate_space(Vec2::splat(13.0));
                        paint_icon(
                            ui.painter(),
                            ir,
                            icon,
                            if mine { accent_c } else { theme.text_primary },
                        );
                    }
                    None => {
                        ui.label(RichText::new(kind.emoji()).size(12.0));
                    }
                }
                let mut cnt_buf = StackStr::<12>::new();
                let _ = write!(cnt_buf, "{count}");
                ui.label(RichText::new(cnt_buf.as_str()).size(11.0).color(if mine {
                    theme.text_highlight
                } else {
                    theme.text_primary
                }));
            });
        });

    if interactive {
        inner.response.interact(Sense::click()).clicked()
    } else {
        false
    }
}

pub fn apply_reaction_toggle(reactions: &mut Vec<(ReactionKind, u32, bool)>, kind: ReactionKind) {
    if let Some((_, cnt, mine)) = reactions.iter_mut().find(|(k, _, _)| *k == kind) {
        if *mine {
            *mine = false;
            *cnt = cnt.saturating_sub(1);
        } else {
            *mine = true;
            *cnt += 1;
        }
        reactions.retain(|(_, c, _)| *c > 0);
    } else {
        reactions.push((kind, 1, true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, PointerButton, RawInput, Rect, pos2, vec2};

    fn raw(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            events,
            ..Default::default()
        }
    }

    /// Кадр с панелью в левом верхнем углу: (выбранная реакция, прямоугольник панели).
    fn frame(
        ctx: &Context,
        panel: &mut ReactionsPanel,
        events: Vec<Event>,
        mine: &[ReactionKind],
    ) -> (Option<ReactionKind>, Rect) {
        let theme = VoxyTheme::espresso();
        let mut picked = None;
        let mut rect = Rect::NOTHING;
        let out = ctx.run_ui(raw(events), |ui| {
            let before = ui.cursor().min;
            picked = panel.show(ui, &theme, |k| mine.contains(&k));
            rect = Rect::from_min_max(before, ui.min_rect().max);
        });
        out.drop_without_applying_deltas();
        (picked, rect)
    }

    fn click(pos: egui::Pos2) -> Vec<Event> {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        vec![Event::PointerMoved(pos), button(true), button(false)]
    }

    #[test]
    fn grid_is_seven_columns_wide_and_taller_than_what_is_visible() {
        assert_eq!(REACTION_COLUMNS, 7);
        assert!(
            reaction_rows() > REACTION_VISIBLE_ROWS,
            "есть что прокручивать"
        );
        assert_eq!(reaction_at(0, 0), Some(ReactionKind::Like));
        assert_eq!(reaction_at(0, 6), Some(ReactionKind::Party));
        assert_eq!(reaction_at(0, 7), None, "восьмой колонки нет");
        assert_eq!(
            reaction_at(1, 0).map(|k| k.emoji()),
            Some("😀"),
            "второй ряд начинается с восьмой реакции"
        );
        let last = reaction_rows() - 1;
        assert!(
            reaction_at(last, REACTION_COLUMNS - 1).is_some(),
            "последний ряд полный"
        );
        assert_eq!(reaction_at(reaction_rows(), 0), None);
    }

    #[test]
    fn panel_shows_four_rows_and_scrolls_the_rest_inside() {
        let ctx = Context::default();
        let mut panel = ReactionsPanel::default();
        frame(&ctx, &mut panel, Vec::new(), &[]);
        let (_, rect) = frame(&ctx, &mut panel, Vec::new(), &[]);
        let full = reaction_rows() as f32 * (CELL.y + GAP);
        let four = REACTION_VISIBLE_ROWS as f32 * (CELL.y + GAP);
        assert!(rect.height() < full, "панель ниже полной сетки: {rect:?}");
        assert!(rect.height() > four - 8.0, "видны четыре ряда: {rect:?}");
        let grid_w = REACTION_COLUMNS as f32 * CELL.x;
        assert!(rect.width() >= grid_w, "семь колонок помещаются: {rect:?}");
    }

    #[test]
    fn clicking_a_cell_picks_that_reaction() {
        let ctx = Context::default();
        let mut panel = ReactionsPanel::default();
        frame(&ctx, &mut panel, Vec::new(), &[]);
        let (_, rect) = frame(&ctx, &mut panel, Vec::new(), &[]);
        // Центр ячейки (ряд 1, колонка 2) — «ТЕСТ» на геометрию: отступ рамки 6 + обводка 1.
        let origin = rect.min + vec2(7.0, 7.0);
        let center = |row: usize, col: usize| {
            origin
                + vec2(
                    col as f32 * (CELL.x + GAP) + CELL.x / 2.0,
                    row as f32 * (CELL.y + GAP) + CELL.y / 2.0,
                )
        };
        frame(
            &ctx,
            &mut panel,
            vec![Event::PointerMoved(center(1, 2))],
            &[],
        );
        let (picked, _) = frame(&ctx, &mut panel, click(center(1, 2)), &[]);
        assert_eq!(picked, reaction_at(1, 2));
        let (picked, _) = frame(&ctx, &mut panel, click(center(0, 0)), &[]);
        assert_eq!(picked, Some(ReactionKind::Like));
        // Клик мимо ячеек (в зазоре за правым краем) ничего не выбирает.
        let (picked, _) = frame(&ctx, &mut panel, click(pos2(790.0, 590.0)), &[]);
        assert_eq!(picked, None);
    }

    #[test]
    fn emoji_layouts_are_cached_between_frames() {
        let ctx = Context::default();
        let mut panel = ReactionsPanel::default();
        frame(&ctx, &mut panel, Vec::new(), &[]);
        frame(&ctx, &mut panel, Vec::new(), &[]);
        let misses = panel.glyphs.stats().misses;
        assert!(misses > 0);
        for _ in 0..3 {
            frame(&ctx, &mut panel, Vec::new(), &[ReactionKind::Like]);
        }
        assert_eq!(
            panel.glyphs.stats().misses,
            misses,
            "повторные кадры не пересобирают текст"
        );
        assert!(panel.glyphs.stats().hits > 0);
    }

    #[test]
    fn only_my_reactions_get_the_highlight_shape() {
        let ctx = Context::default();
        let mut panel = ReactionsPanel::default();
        let shapes = |panel: &mut ReactionsPanel, mine: &[ReactionKind]| {
            let theme = VoxyTheme::espresso();
            let out = ctx.run_ui(raw(Vec::new()), |ui| {
                panel.show(ui, &theme, |k| mine.contains(&k));
            });
            let n = out.shapes.len();
            out.drop_without_applying_deltas();
            n
        };
        shapes(&mut panel, &[]);
        let none = shapes(&mut panel, &[]);
        let one = shapes(&mut panel, &[ReactionKind::Heart]);
        assert_eq!(one, none + 1, "моя реакция добавляет одну подложку");
    }
}
