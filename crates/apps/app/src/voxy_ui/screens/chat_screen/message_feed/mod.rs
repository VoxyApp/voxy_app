pub mod bubble;
pub mod conversation;
pub mod measure;
pub mod reactions;

pub use conversation::draw_chat_conversation_pane;

use crate::voxy_ui::components::PointerSnapshot;
use crate::voxy_ui::theme::VoxyTheme;
use crate::voxy_ui::{ChatsScreenState, ConvKey, DataManager, ReactionKind, ViewKey, ViewReport};
use egui::{RichText, ScrollArea, Ui, Vec2};
use lib_protocol::identifiers::MessageId;
use lib_utils::time::Duration;

/// Небольшой буфер вокруг видимой области, чтобы при плавном скролле не было пустых кадров,
/// но при этом не рендерились лишние пузыри далеко за пределами экрана.
pub const FEED_CULL_MARGIN: f32 = 48.0;

/// Лента сообщений на оконной модели.
pub fn draw_message_feed(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    conv: ConvKey,
    ctx_num_id: u64,
    is_server_channel: bool,
) {
    voxy_common::alloc_scope!("feed::draw");
    // Ключ вью включает окно (панель): один и тот же чат в двух панелях получает независимые
    // якорь, прокрутку и высоты. Общими остаются мастер сообщений и кэш пузырей.
    let pane = ui.id().with(("feed_pane", ctx_num_id)).value();
    let key: ViewKey = (conv, pane);
    let pass = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    // Высоты сбрасываются только при смене ширины переноса (ступенями), а не на каждый пиксель
    // ресайза сплита.
    let width_id = egui::Id::new(("feed_bubble_w", pane));
    let prev_w = ui.data(|d| d.get_temp::<f32>(width_id));
    let dragging = voxy_dock::panel_cache::read_frame_facts(ui.ctx(), false).dragging;
    let layout_w = bubble::settle_bubble_width(prev_w, ui.available_width(), dragging);
    ui.data_mut(|d| d.insert_temp(width_id, layout_w));
    state.feed_bubble_w = layout_w;
    let mut frame = dm.begin_message_view(key, pass, now, layout_w);
    let mut retry = false;
    if let Some(error) = dm.message_runtime_error(conv) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(error).color(theme.text_muted));
            retry = ui.button("Повторить загрузку").clicked();
        });
    }
    if retry {
        dm.retry_message_history(conv);
    }
    measure::measure_unseen_messages(ui, state, dm, theme, key, &mut frame);

    let mut area = ScrollArea::vertical()
        .id_salt((
            "unified_chat_feed_scroll",
            is_server_channel,
            ctx_num_id,
            ui.id(),
        ))
        .stick_to_bottom(true)
        .auto_shrink([false, false]);
    if let Some(offset) = frame.scroll_to.take() {
        area = area.vertical_scroll_offset(offset);
    }
    // Замер: программная прокрутка именно этой ленты (по id чата), накапливается между кадрами.
    #[cfg(feature = "alloc-profiling")]
    let bench_requested = state
        .bench_scroll
        .get(&ctx_num_id)
        .and_then(|s| s.next_offset());
    #[cfg(feature = "alloc-profiling")]
    if let Some(off) = bench_requested {
        area = area.vertical_scroll_offset(off.max(0.0));
    }

    let feed_input = bubble::FeedInput {
        snap: PointerSnapshot::read(ui.ctx()),
        owner: ui.id().with(("reactions_owner", ctx_num_id)),
        pass: ui.ctx().cumulative_pass_nr(),
        facts: voxy_dock::panel_cache::read_frame_facts(ui.ctx(), false),
        style_sig: bubble::bubble_style_sig(theme, dm.auth().username_hash()),
    };
    let mut positions = std::mem::take(&mut frame.positions);
    let mut toggle: Option<(MessageId, ReactionKind)> = None;
    let mut content_w = 0.0;
    // Видимая область в координатах экрана (содержимое прокрутки лежит в тех же координатах).
    let viewport = ui
        .clip_rect()
        .intersect(ui.max_rect())
        .expand2(Vec2::new(0.0, FEED_CULL_MARGIN));
    let cull = state.cull_offscreen;
    let output = area.show(ui, |ui| {
        let origin = ui.cursor().min.y;
        let width = ui.available_width();
        content_w = width;

        if frame.above_px > 0.0 {
            ui.allocate_space(Vec2::new(width, frame.above_px));
        }
        if frame.is_empty {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                let text = if frame.loading_older {
                    "Загрузка истории…"
                } else {
                    "Нет сообщений в этом чате."
                };
                ui.label(RichText::new(text).color(theme.text_muted));
            });
        }
        // Сообщения вне экрана не раскладываем и не рисуем: резервируем место по измеренной высоте.
        // Измеренная высота — вся строка вместе с интервалом, а `allocate_space` добавит его сам.
        let item_spacing = ui.spacing().item_spacing.y;
        for msg in frame.messages() {
            let top_screen = ui.cursor().min.y;
            let top = top_screen - origin;
            let known_h = dm
                .known_height(key, msg.id)
                .unwrap_or_else(|| bubble::measure_message_row_height(ui, state, dm, msg, theme));

            if cull && (top_screen + known_h < viewport.min.y || top_screen > viewport.max.y) {
                ui.allocate_space(Vec2::new(width, (known_h - item_spacing).max(0.0)));
                // Как `add_space` в настоящей ленте: занятая область доходит до курсора.
                ui.expand_to_include_y(ui.cursor().min.y);
                positions.push((msg.id, top, ui.cursor().min.y - origin));
                continue;
            }
            if let Some(kind) =
                bubble::draw_message_bubble(ui, state, dm, msg, theme, Some(&feed_input), known_h)
            {
                toggle = Some((msg.id, kind));
            }
            if msg.is_own {
                bubble::draw_delivery_status(ui, dm, conv, msg.id, theme);
            }
            ui.add_space(6.0);
            bubble::learn_row_height(msg, ui.cursor().min.y - top_screen);
            positions.push((msg.id, top, ui.cursor().min.y - origin));
        }
        if frame.below_px > 0.0 {
            ui.allocate_space(Vec2::new(width, frame.below_px));
        }
    });

    // Окно реакций: закрывается прокруткой ленты, кликом мимо и Esc; рисуется один раз за кадр.
    state
        .reactions
        .on_scroll(feed_input.owner, output.state.offset.y);
    #[cfg(feature = "alloc-profiling")]
    if let Some(scroll) = state.bench_scroll.get_mut(&ctx_num_id) {
        scroll.observe(bench_requested, output.state.offset.y);
    }
    if let Some(open_id) = state.reactions.open_key() {
        let Some(open_msg) = frame.messages().find(|m| m.id == open_id) else {
            // Сообщение выгружено или удалено — окну не к чему привязываться.
            state.reactions.close();
            return finish_feed(ui, dm, conv, key, positions, &output, content_w, toggle);
        };
        let mine = |kind: ReactionKind| {
            open_msg
                .reactions
                .iter()
                .any(|(k, _, mine)| *k == kind && *mine)
        };
        let shown = state.reactions.show(
            ui.ctx(),
            &feed_input.snap,
            feed_input.owner,
            feed_input.pass,
            |ui| state.reactions_panel.show(ui, theme, mine),
        );
        if let Some(kind) = shown.and_then(|s| s.inner) {
            toggle = Some((open_id, kind));
            state.reactions.close();
        }
    }

    finish_feed(ui, dm, conv, key, positions, &output, content_w, toggle);
}

#[allow(clippy::too_many_arguments)]
fn finish_feed(
    ui: &mut Ui,
    dm: &mut DataManager,
    conv: ConvKey,
    key: ViewKey,
    positions: Vec<(MessageId, f32, f32)>,
    output: &egui::scroll_area::ScrollAreaOutput<()>,
    content_w: f32,
    toggle: Option<(MessageId, ReactionKind)>,
) {
    let needs_frame = dm.end_message_view(
        key,
        ViewReport {
            positions,
            offset: output.state.offset.y,
            viewport_h: output.inner_rect.height(),
            content_h: output.content_size.y,
            content_w,
        },
    );
    if let Some((id, kind)) = toggle {
        dm.update_message(conv, id, |m| {
            reactions::apply_reaction_toggle(&mut m.reactions, kind)
        });
    }
    if needs_frame {
        ui.ctx().request_repaint();
    }
    if dm.history_pending() {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::ClippedShape;
    use egui::{Context, Event, RawInput, Rect, pos2, vec2};

    const CONV: ConvKey = ConvKey::Chat(9_001);

    struct Feed {
        ctx: Context,
        dm: DataManager,
        state: ChatsScreenState,
        theme: VoxyTheme,
    }

    impl Feed {
        fn new(count: usize, cull: bool) -> Self {
            let mut dm = DataManager::default();
            for i in 0..count {
                dm.push_message(CONV, |id| crate::voxy_ui::data::types::ChatMessageItem {
                    id,
                    author: "тест".into(),
                    is_own: i % 2 == 0,
                    text: format!(
                        "сообщение {i}: достаточно длинный текст, чтобы пузырь занимал несколько строк в ленте"
                    ),
                    timestamp: "сейчас".into(),
                    attachment: None,
                    reactions: Vec::new(),
                    rev: 0,
                });
            }
            let state = ChatsScreenState {
                cull_offscreen: cull,
                ..Default::default()
            };
            Self {
                ctx: Context::default(),
                dm,
                state,
                theme: VoxyTheme::espresso(),
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Vec<ClippedShape> {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let Self {
                ctx,
                dm,
                state,
                theme,
            } = self;
            let out = ctx.run_ui(raw, |ui| {
                draw_message_feed(ui, state, dm, theme, CONV, 0, false);
            });
            let shapes = out.shapes.clone();
            out.drop_without_applying_deltas();
            shapes
        }

        fn settle(&mut self) -> Vec<ClippedShape> {
            let far = || vec![Event::PointerMoved(pos2(5.0, 5.0))];
            let mut last = Vec::new();
            for _ in 0..8 {
                last = self.frame(far());
            }
            last
        }
    }

    /// Только то, что попадает в видимую область (остальное тесселятор отбросит).
    fn visible(shapes: &[ClippedShape]) -> Vec<&ClippedShape> {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        shapes
            .iter()
            .filter(|s| s.shape.visual_bounding_rect().intersects(screen))
            .collect()
    }

    /// Отсечение невидимых пузырей не меняет ни одной видимой фигуры: ни положения, ни вида.
    #[test]
    fn culling_offscreen_messages_does_not_change_what_is_painted() {
        let mut full = Feed::new(60, false);
        let mut culled = Feed::new(60, true);
        let a = full.settle();
        let b = culled.settle();
        let (a, b) = (visible(&a), visible(&b));
        assert!(!a.is_empty());
        assert_eq!(a.len(), b.len(), "число видимых фигур");
        assert!(
            a.iter().zip(&b).all(|(x, y)| x.shape == y.shape),
            "видимая геометрия расходится после отсечения"
        );
    }

    #[test]
    fn culling_keeps_the_layout_after_the_user_scrolls_up() {
        let scroll = |f: &mut Feed| {
            f.frame(vec![
                Event::PointerMoved(pos2(400.0, 300.0)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, 900.0),
                    modifiers: Default::default(),
                    phase: egui::TouchPhase::Move,
                },
            ]);
            for _ in 0..12 {
                f.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
            }
        };
        let mut full = Feed::new(60, false);
        let mut culled = Feed::new(60, true);
        full.settle();
        culled.settle();
        scroll(&mut full);
        scroll(&mut culled);
        let a = full.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
        let b = culled.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
        let (a, b) = (visible(&a), visible(&b));
        assert_eq!(a.len(), b.len());
        assert!(a.iter().zip(&b).all(|(x, y)| x.shape == y.shape));
    }

    #[test]
    fn culling_allocates_far_less_than_laying_out_every_bubble() {
        let allocs = |cull: bool| {
            let mut f = Feed::new(60, cull);
            f.settle();
            let far = || vec![Event::PointerMoved(pos2(5.0, 5.0))];
            voxy_common::alloc::tracker::measure_allocs(|| {
                f.frame(far());
            })
            .0
        };
        let (full, culled) = (allocs(false), allocs(true));
        eprintln!(
            "кадр ленты, 60 сообщений: без отсечения {full} аллокаций, с отсечением {culled}"
        );
        assert!(
            culled < full,
            "отсечение не должно увеличивать аллокации: {culled} против {full}"
        );
    }
}
