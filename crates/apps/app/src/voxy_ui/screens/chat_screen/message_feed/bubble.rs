use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{PointerSnapshot, Triggers};
use crate::voxy_ui::components::{WaveformStyle, voxy_audio_waveform};
use crate::voxy_ui::data::bubble_cache::BubblePlacement;
use crate::voxy_ui::theme::VoxyTheme;
use crate::voxy_ui::{
    ChatMessageItem, ChatsScreenState, DataManager, MessageAttachment, ReactionKind,
};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Label, Layout, Margin, Pos2,
    Rect, RichText, Sense, Stroke, StrokeKind, TextFormat, Ui, Vec2, WidgetText,
};
use std::fmt::Write;
use std::sync::Arc;
use voxy_common::components::text::mention::{self, MentionStyle};
use voxy_common::str::StackStr;
use voxy_dock::panel_cache::{
    Decision, FrameFacts, NodeFacts, NodeKey, begin_capture, finish_capture, fully_visible,
    replay_translated,
};

/// Что лента сообщает пузырю о кадре: ввод, чьё окно реакций и проход egui. В невидимом
/// измерительном проходе `None` — пузырь только рисуется, окно не открывается.
pub struct FeedInput {
    pub snap: PointerSnapshot,
    pub owner: egui::Id,
    pub pass: u64,
    /// Факты кадра для кэша геометрии (указатель, ввод).
    pub facts: FrameFacts,
    /// Подпись всего, что красит пузырь, кроме самого сообщения: тема, имя пользователя.
    pub style_sig: u32,
}

/// Подпись внешнего вида пузыря: цвета темы и хэш имени пользователя (от него зависит, какие
/// упоминания «мои»). Считается раз за кадр ленты.
pub fn bubble_style_sig(theme: &VoxyTheme, username_hash: u32) -> u32 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    for color in [
        theme.accent,
        theme.accent_light,
        theme.accent_muted,
        theme.bg_card,
        theme.bg_element,
        theme.bg_hover,
        theme.border_subtle,
        theme.status_online,
        theme.text_highlight,
        theme.text_muted,
        theme.text_primary,
    ] {
        color.to_array().hash(&mut hasher);
    }
    username_hash.hash(&mut hasher);
    hasher.finish() as u32
}

/// Проверяет, находится ли курсор в пределах конкретного пузыря (или активен тачскрин).
/// Только один пузырь под курсором получает `true` и создаёт интерактивные сенсы/выделение.
fn is_bubble_under_pointer(
    ui: &Ui,
    allow_interactive: bool,
    precise_rect: Option<Rect>,
    row_height_hint: f32,
) -> bool {
    if !allow_interactive {
        return false;
    }
    if ui.input(|i| i.has_touch_screen()) {
        return true;
    }
    let Some(pos) = ui.ctx().pointer_hover_pos() else {
        return false;
    };
    if let Some(rect) = precise_rect {
        return rect.contains(pos);
    }
    let probe_h = if row_height_hint > 0.0 {
        row_height_hint
    } else {
        120.0
    };
    let row_probe_rect =
        Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), probe_h));
    row_probe_rect.contains(pos)
}

thread_local! {
    /// Поправка оценки высоты по классам сообщений (свои/чужие × без вложения/голос/файл).
    static ROW_HEIGHT_BIAS: std::cell::Cell<[f32; 6]> = const { std::cell::Cell::new([0.0; 6]) };
    /// Оценки, по которым сообщение ещё не рисовалось по-настоящему.
    static PENDING_ESTIMATES: std::cell::RefCell<rustc_hash::FxHashMap<lib_protocol::identifiers::MessageId, f32>> =
        std::cell::RefCell::new(rustc_hash::FxHashMap::default());
}

fn height_class(msg: &ChatMessageItem) -> usize {
    let attachment = match msg.attachment {
        None => 0,
        Some(MessageAttachment::VoiceNote { .. }) => 1,
        Some(MessageAttachment::File { .. }) => 2,
    };
    attachment * 2 + usize::from(msg.is_own)
}

/// Сообщает оценщику реальную высоту строки: первое настоящее рисование сообщения, высоту
/// которого оценили формулой, подтягивает поправку его класса. Дальше оценки точнее.
pub fn learn_row_height(msg: &ChatMessageItem, real: f32) {
    let Some(estimated) = PENDING_ESTIMATES.with(|m| m.borrow_mut().remove(&msg.id)) else {
        return;
    };
    let err = real - estimated;
    if err.abs() <= 0.5 {
        return;
    }
    let class = height_class(msg);
    ROW_HEIGHT_BIAS.with(|bias| {
        let mut all = bias.get();
        all[class] += err * 0.5;
        bias.set(all);
    });
}

/// Быстрый расчёт высоты строки сообщения для прохода `feed::measure`: без `Frame::show`,
/// вложенных `Ui` и виджетов реакций/вложений.
pub fn measure_message_row_height(
    ui: &mut Ui,
    state: &ChatsScreenState,
    dm: &mut DataManager,
    msg: &ChatMessageItem,
    theme: &VoxyTheme,
) -> f32 {
    let max_bubble_w = frame_bubble_width(state, ui);
    let item_spacing_y = ui.spacing().item_spacing.y;

    let frame_pad_v = 7.0 * 2.0 + 2.0;
    let mut inner_h = 0.0;

    if !msg.is_own {
        let author_h = ui.fonts_mut(|f| f.row_height(&FontId::proportional(11.5)));
        inner_h += author_h + item_spacing_y + 1.0 + item_spacing_y;
    }

    let text = msg.text.as_str();
    let has_mention = mention::has_mention(text);
    let (galley, _) = dm.message_galley_with_mentions(
        ui.ctx(),
        msg,
        text_theme_sig(theme),
        max_bubble_w,
        || {
            if has_mention {
                Some(mention::find_mentions(text).into())
            } else {
                None
            }
        },
        |wrap, username, spans| {
            let my_handle = username.trim().trim_start_matches('@').to_lowercase();
            let style = MentionStyle {
                plain: message_text_format(theme.text_primary),
                me: message_text_format(theme.status_online),
                other: message_text_format(theme.accent_light),
            };
            let spans = spans.unwrap_or(&[]);
            mention::build_job(text, spans, &style, &my_handle, wrap)
        },
    );
    inner_h += galley.size().y;

    if let Some(att) = &msg.attachment {
        inner_h += item_spacing_y + 5.0 + item_spacing_y;
        inner_h += match att {
            MessageAttachment::VoiceNote { .. } => 26.0 + 6.0 * 2.0 + 2.0,
            MessageAttachment::File { .. } => 40.0,
        };
    }

    inner_h += item_spacing_y + 4.0 + item_spacing_y + super::reactions::reaction_row_height(ui);

    let mut total_h = frame_pad_v + inner_h;
    if msg.is_own {
        total_h += item_spacing_y + TICK_ROW_H;
    }
    let estimate =
        total_h + item_spacing_y + 6.0 + ROW_HEIGHT_BIAS.with(|b| b.get()[height_class(msg)]);
    PENDING_ESTIMATES.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 4096 {
            m.clear();
        }
        m.insert(msg.id, estimate);
    });
    estimate
}

/// Пузырь сообщения. Реакции выбираются в окне, которое лента показывает один раз за кадр
/// (`ChatsScreenState::reactions`): здесь пузырь лишь сообщает, что по нему кликнули ПКМ/тапом.
pub fn draw_message_bubble(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    msg: &ChatMessageItem,
    theme: &VoxyTheme,
    feed: Option<&FeedInput>,
    row_height_hint: f32,
) -> Option<ReactionKind> {
    voxy_common::alloc_scope!("feed::bubble");
    let outcome = match feed {
        Some(feed) if is_cacheable(msg) => {
            draw_bubble_cached(ui, state, dm, msg, theme, feed, row_height_hint)
        }
        _ => draw_bubble_body(ui, state, dm, msg, theme, feed.is_some(), row_height_hint),
    };
    if let Some(feed) = feed {
        state.reactions.trigger(
            &feed.snap,
            &Triggers::default(),
            msg.id,
            feed.owner,
            outcome.rect,
            outcome.pill_hit,
            feed.pass,
        );
    }
    outcome.toggled
}

/// Итог отрисовки пузыря.
struct BubbleOutcome {
    /// Прямоугольник пузыря: хитбокс для ПКМ/тапа.
    rect: Rect,
    /// Строка сообщения целиком: сколько места она занимает.
    row: Rect,
    toggled: Option<ReactionKind>,
    /// Клик попал по плашке реакции внутри пузыря — окно реакций не переключаем.
    pill_hit: bool,
}

/// Допустимые ширины переноса текста пузыря, px (по возрастанию). Всего 4 уровня: при ресайзе
/// панели текст перекладывается лишь на трёх порогах, поэтому кэши высот и галли не
/// инвалидируются постоянно, а при двух открытых чатах ресайз не вызывает лавину раскладок.
pub const BUBBLE_WIDTH_LEVELS: [f32; 4] = [200.0, 300.0, 400.0, 480.0];
const BUBBLE_WIDTH_FACTOR: f32 = 0.72;

/// Ширина пузыря для доступной ширины ленты: наибольший уровень, не превышающий
/// `available * 0.72`; не меньше первого уровня. Панели шире ~667 px всегда дают 480.
pub fn snap_bubble_width(available: f32) -> f32 {
    let raw = available * BUBBLE_WIDTH_FACTOR;
    BUBBLE_WIDTH_LEVELS
        .iter()
        .rev()
        .copied()
        .find(|&level| level <= raw)
        .unwrap_or(BUBBLE_WIDTH_LEVELS[0])
}

/// Порог гистерезиса, px от «сырой» ширины (`available * 0.72`): вернуться на больший уровень
/// можно, лишь пройдя его порог с запасом — колебания у границы не дают мерцания.
const BUBBLE_HYSTERESIS: f32 = 16.0;

/// Ширина пузыря для ленты с учётом предыдущего уровня.
/// - Панель сузилась — уровень уменьшается сразу (иначе пузырь шире панели).
/// - Панель выросла — уровень растёт только с запасом `BUBBLE_HYSTERESIS` и не во время
///   перетаскивания: пока тянут разделитель, текст не перекладывается вверх, единственный
///   перескок происходит после отпускания.
pub fn settle_bubble_width(prev: Option<f32>, available: f32, dragging: bool) -> f32 {
    let target = snap_bubble_width(available);
    let Some(prev) = prev else {
        return target;
    };
    if target <= prev {
        return target;
    }
    let raw = available * BUBBLE_WIDTH_FACTOR;
    if dragging || raw < target + BUBBLE_HYSTERESIS {
        prev
    } else {
        target
    }
}

/// Ширина пузыря текущей ленты: выставлена лентой (`settle_bubble_width`), иначе по доступной.
fn frame_bubble_width(state: &ChatsScreenState, ui: &Ui) -> f32 {
    if state.feed_bubble_w > 0.0 {
        state.feed_bubble_w
    } else {
        snap_bubble_width(ui.available_width())
    }
}

fn draw_bubble_body(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    msg: &ChatMessageItem,
    theme: &VoxyTheme,
    allow_interactive: bool,
    row_height_hint: f32,
) -> BubbleOutcome {
    let mut toggled_kind = None;
    let mut pill_hit = false;
    let max_bubble_w = frame_bubble_width(state, ui);
    let align = if msg.is_own { Align::Max } else { Align::Min };

    // Единственный гейт интерактивности для всего пузыря целиком:
    // если курсора нет на этом пузыре — ни текст (selectable), ни реакции, ни кнопки вложений
    // не создают Sense/Response.
    let bubble_interactive = is_bubble_under_pointer(ui, allow_interactive, None, row_height_hint);

    let laid_out = ui.with_layout(Layout::top_down(align), |ui| {
        let fill = if msg.is_own {
            Color32::from_rgb(0x1e, 0x33, 0x28)
        } else {
            theme.bg_card
        };
        let stroke = if msg.is_own {
            Stroke::new(1.0, Color32::from_rgb(0x2a, 0x48, 0x39))
        } else {
            Stroke::new(1.0, theme.border_subtle)
        };
        let rounding = if msg.is_own {
            CornerRadius {
                nw: 14,
                ne: 14,
                sw: 14,
                se: 4,
            }
        } else {
            CornerRadius {
                nw: 14,
                ne: 14,
                se: 14,
                sw: 4,
            }
        };

        let mut open_file_pair: Option<(String, String)> = None;

        let frame = Frame::new()
            .fill(fill)
            .stroke(stroke)
            .corner_radius(rounding)
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_max_width(max_bubble_w);

                if !msg.is_own {
                    ui.label(
                        RichText::new(msg.author.as_str())
                            .strong()
                            .size(11.5)
                            .color(theme.accent_muted),
                    );
                    ui.add_space(1.0);
                }

                render_rich_message_text(ui, dm, msg, theme, bubble_interactive);

                if let Some(att) = &msg.attachment {
                    ui.add_space(5.0);
                    match att {
                        MessageAttachment::VoiceNote {
                            duration_secs,
                            samples,
                        } => {
                            let is_playing = state.playing_voice_msg_id == Some(msg.id);
                            Frame::new()
                                .fill(theme.bg_element)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let p_rect = if bubble_interactive {
                                            let (r, p_resp) = ui.allocate_exact_size(
                                                Vec2::splat(26.0),
                                                Sense::click(),
                                            );
                                            if p_resp.clicked() {
                                                state.playing_voice_msg_id =
                                                    if is_playing { None } else { Some(msg.id) };
                                            }
                                            r
                                        } else {
                                            ui.allocate_space(Vec2::splat(26.0)).1
                                        };
                                        ui.painter().rect_filled(
                                            p_rect,
                                            CornerRadius::same(13),
                                            theme.accent,
                                        );
                                        paint_icon(
                                            ui.painter(),
                                            p_rect.shrink(6.5),
                                            if is_playing {
                                                VoxyIcon::Pause
                                            } else {
                                                VoxyIcon::Play
                                            },
                                            theme.text_highlight,
                                        );

                                        let wave_w = (max_bubble_w - 108.0).max(96.0);
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(wave_w, 26.0),
                                            Layout::top_down(Align::Min),
                                            |ui| {
                                                voxy_audio_waveform(
                                                    ui,
                                                    samples,
                                                    WaveformStyle::SymmetricBars,
                                                    is_playing,
                                                    26.0,
                                                );
                                            },
                                        );

                                        let mut dur_label = StackStr::<16>::new();
                                        let _ = write!(dur_label, "0:{duration_secs:02}");
                                        ui.label(
                                            RichText::new(dur_label.as_str())
                                                .monospace()
                                                .size(10.5)
                                                .color(theme.text_muted),
                                        );
                                    });
                                });
                        }
                        MessageAttachment::File { name, size_label } => {
                            let desired =
                                Vec2::new((max_bubble_w - 24.0).clamp(160.0, 280.0), 40.0);
                            let (f_rect, hovered, clicked) = if bubble_interactive {
                                let (r, resp) = ui.allocate_exact_size(desired, Sense::click());
                                (r, resp.hovered(), resp.clicked())
                            } else {
                                let (_, r) = ui.allocate_space(desired);
                                (r, false, false)
                            };
                            if ui.is_rect_visible(f_rect) {
                                let p = ui.painter();
                                p.rect_filled(
                                    f_rect,
                                    CornerRadius::same(8),
                                    if hovered {
                                        theme.bg_hover
                                    } else {
                                        theme.bg_element
                                    },
                                );
                                p.rect_stroke(
                                    f_rect,
                                    CornerRadius::same(8),
                                    Stroke::new(1.0, theme.border_subtle),
                                    StrokeKind::Inside,
                                );
                                paint_icon(
                                    p,
                                    Rect::from_center_size(
                                        Pos2::new(f_rect.left() + 18.0, f_rect.center().y),
                                        Vec2::splat(16.0),
                                    ),
                                    VoxyIcon::File,
                                    theme.accent_muted,
                                );
                                p.text(
                                    Pos2::new(f_rect.left() + 34.0, f_rect.top() + 8.0),
                                    Align2::LEFT_TOP,
                                    name.as_str(),
                                    FontId::proportional(12.0),
                                    theme.text_highlight,
                                );
                                let mut sub_buf = StackStr::<64>::new();
                                let _ = write!(sub_buf, "{size_label} • Открыть предпросмотр");
                                p.text(
                                    Pos2::new(f_rect.left() + 34.0, f_rect.top() + 23.0),
                                    Align2::LEFT_TOP,
                                    sub_buf.as_str(),
                                    FontId::proportional(10.5),
                                    theme.accent_light,
                                );
                            }
                            if clicked {
                                open_file_pair = Some((name.clone(), size_label.clone()));
                            }
                        }
                    }
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.set_min_height(super::reactions::reaction_row_height(ui));
                    for &(kind, count, mine) in &msg.reactions {
                        if super::reactions::draw_reaction_pill(
                            ui,
                            kind,
                            count,
                            mine,
                            msg.is_own,
                            theme,
                            bubble_interactive,
                        ) {
                            toggled_kind = Some(kind);
                            pill_hit = true;
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(msg.timestamp.as_str()).size(10.0).color(
                            if msg.is_own {
                                theme.accent_muted
                            } else {
                                theme.text_muted
                            },
                        ));
                    });
                });
            });

        if let Some((fname, fsize)) = open_file_pair {
            let _pr = dm.ui().active_dialog_rect.unwrap_or_else(|| {
                let _mr = ui.clip_rect();
                [_mr.min.x, _mr.min.y, _mr.max.x, _mr.max.y]
            });
            dm.ui().open_file_preview(&fname, &fsize);
            if let Some(_p) = dm.ui().file_preview.as_mut() {
                _p.context_rect = Some(_pr);
            }
        }
        frame.response.rect
    });

    learn_row_height(msg, laid_out.response.rect.height());

    BubbleOutcome {
        rect: laid_out.inner,
        row: laid_out.response.rect,
        toggled: toggled_kind,
        pill_hit,
    }
}

/// Кэшировать можно не всё: файлы показывают прогресс передачи и зависят от видимости.
fn is_cacheable(msg: &ChatMessageItem) -> bool {
    !matches!(
        msg.attachment,
        Some(crate::voxy_ui::data::types::MessageAttachment::File { .. })
    )
}

/// Пузырь с кэшем геометрии: если сообщение не менялось, ширина и тема те же, а указатель
/// далеко и ввода нет — фигуры воспроизводятся со сдвигом, без раскладки и виджетов.
fn draw_bubble_cached(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    msg: &ChatMessageItem,
    theme: &VoxyTheme,
    feed: &FeedInput,
    row_height_hint: f32,
) -> BubbleOutcome {
    let width = ui.available_width();
    let is_playing = state.playing_voice_msg_id == Some(msg.id);
    let origin = ui.cursor().min;
    let bubble_w = frame_bubble_width(state, ui);
    let id = (
        msg.id,
        (width.round() as u32 & 0xFFFF) | ((bubble_w as u32) << 16),
    );
    let rev = u64::from(msg.rev) | (u64::from(is_playing) << 32);
    let key = NodeKey::new(
        Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 0.0)),
        ui.ctx().pixels_per_point(),
        feed.style_sig,
        rev,
    );
    let placement = dm.bubble_cache().extra(&id);
    // Используем точный прямоугольник самого пузыря (`rel_rect`), а не всю ширину ленты `width`,
    // чтобы движение курсора по пустому пространству ленты рядом с пузырями не сбрасывало Replay.
    let precise_bubble_rect = placement.map(|p| p.rel_rect.translate(origin.to_vec2()));
    let under_pointer = is_bubble_under_pointer(ui, true, precise_bubble_rect, row_height_hint);

    // У самого контейнера пузыря нет hover-состояния: убираем 8 px запас (`hover_margin = 0.0`),
    // чтобы курсор в зазоре 6 px между сообщениями не будил сразу 2–3 соседних пузыря.
    let bubble_facts = FrameFacts {
        hover_margin: 0.0,
        ..feed.facts
    };
    let node = NodeFacts {
        rect: precise_bubble_rect.unwrap_or_else(|| {
            Rect::from_min_size(
                origin,
                Vec2::new(width, placement.map_or(0.0, |p| p.used.y)),
            )
        }),
        focus_inside: under_pointer,
        animating: is_playing,
    };
    let decision = dm
        .bubble_cache()
        .lookup(&id, Some(&key), &bubble_facts, &node);

    if decision == Decision::Replay
        && !under_pointer
        && let Some(place) = placement
        && let Some((shapes, _)) = dm.bubble_cache().replay_parts(&id)
    {
        replay_translated(ui, &shapes, origin - place.origin, place.clip);
        ui.allocate_space(place.used);
        return BubbleOutcome {
            rect: place.rel_rect.translate(origin.to_vec2()),
            row: Rect::from_min_size(origin, place.used),
            toggled: None,
            pill_hit: false,
        };
    }

    // Если курсор над пузырём, снимок в кэш всё равно не пишется — не тратим аллокации на захват.
    if under_pointer {
        return draw_bubble_body(ui, state, dm, msg, theme, true, row_height_hint);
    }

    let mark = begin_capture(ui);
    let outcome = draw_bubble_body(ui, state, dm, msg, theme, true, row_height_hint);
    if fully_visible(ui, outcome.row) {
        let mut shapes = Vec::new();
        finish_capture(ui.ctx(), mark, &mut shapes);
        dm.bubble_cache().store_with(
            id,
            key,
            shapes,
            Vec::new(),
            false,
            BubblePlacement {
                origin,
                rel_rect: outcome.rect.translate(-origin.to_vec2()),
                used: outcome.row.size(),
                clip: mark.clip,
            },
        );
    }
    outcome
}

pub fn draw_delivery_status(
    ui: &mut Ui,
    dm: &mut DataManager,
    conv: crate::voxy_ui::ConvKey,
    id: lib_protocol::identifiers::MessageId,
    theme: &VoxyTheme,
) {
    use crate::voxy_ui::data_manager::DeliveryState;
    let mut retry = false;
    ui.with_layout(Layout::top_down(Align::Max), |ui| {
        // Статус всегда занимает одну и ту же высоту: смена состояния не двигает ленту.
        match dm.delivery_state(conv, id) {
            Some(DeliveryState::Failed(error)) => {
                ui.label(RichText::new(&**error).small().color(theme.text_muted));
                retry = ui.small_button("Повторить отправку").clicked();
            }
            // Сохраняется / ждёт сервер: галочек ещё нет.
            Some(DeliveryState::Saving | DeliveryState::Pending) | None => {
                paint_ticks(ui, 0, false, theme);
            }
            // Одна галочка — получено сервером.
            Some(DeliveryState::Accepted) => paint_ticks(ui, 1, false, theme),
            // Две галочки — получено адресатом.
            Some(DeliveryState::Delivered) => paint_ticks(ui, 2, false, theme),
            // Две закрашенные — прочитано адресатом.
            Some(DeliveryState::Read) => paint_ticks(ui, 2, true, theme),
        }
    });
    if retry {
        dm.retry_message(conv, id);
    }
}

const TICK_ROW_H: f32 = 12.0;
const TICK_STEP_X: f32 = 6.0;

/// Рисует `count` галочек фиксированного размера; `filled` — цветные (прочитано).
fn paint_ticks(ui: &mut Ui, count: usize, filled: bool, theme: &VoxyTheme) {
    let width = 12.0 + TICK_STEP_X;
    let (_, rect) = ui.allocate_space(Vec2::new(width, TICK_ROW_H));
    if count == 0 || !ui.is_rect_visible(rect) {
        return;
    }
    let (color, stroke_w) = if filled {
        (theme.accent_light, 1.8)
    } else {
        (theme.text_muted, 1.4)
    };
    let stroke = Stroke::new(stroke_w, color);
    let painter = ui.painter();
    for i in 0..count {
        let x = rect.left() + i as f32 * TICK_STEP_X;
        let a = Pos2::new(x + 1.0, rect.top() + 6.5);
        let b = Pos2::new(x + 4.5, rect.top() + 10.0);
        let c = Pos2::new(x + 11.0, rect.top() + 2.5);
        painter.line_segment([a, b], stroke);
        painter.line_segment([b, c], stroke);
    }
}

/// Подпись цветов темы, от которых зависит раскладка текста (часть ключа кэша).
fn text_theme_sig(theme: &VoxyTheme) -> u32 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    for color in [theme.text_primary, theme.status_online, theme.accent_light] {
        color.to_array().hash(&mut hasher);
    }
    hasher.finish() as u32
}

fn message_text_format(color: Color32) -> TextFormat {
    TextFormat {
        font_id: FontId::proportional(13.0),
        color,
        ..Default::default()
    }
}

/// Текст сообщения: при `interactive == false` (курсор вне этого пузыря) рисует готовую
/// `Galley` через `painter().galley(...)` без `Label`, `Sense`, `Response` и выделения.
/// При `interactive == true` (только для пузыря под курсором) включает `Label` с `.selectable(true)`.
pub fn render_rich_message_text(
    ui: &mut Ui,
    dm: &mut DataManager,
    msg: &ChatMessageItem,
    theme: &VoxyTheme,
    interactive: bool,
) {
    voxy_common::alloc_scope!("feed::rich_text");
    let text = msg.text.as_str();
    let has_mention = mention::has_mention(text);

    let (galley, cached_spans) = {
        voxy_common::alloc_scope!("feed::rich_text_lookup");
        dm.message_galley_with_mentions(
            ui.ctx(),
            msg,
            text_theme_sig(theme),
            ui.available_width(),
            || {
                if has_mention {
                    Some(mention::find_mentions(text).into())
                } else {
                    None
                }
            },
            |wrap, username, spans| {
                let my_handle = username.trim().trim_start_matches('@').to_lowercase();
                let style = MentionStyle {
                    plain: message_text_format(theme.text_primary),
                    me: message_text_format(theme.status_online),
                    other: message_text_format(theme.accent_light),
                };
                let spans = spans.unwrap_or(&[]);
                mention::build_job(text, spans, &style, &my_handle, wrap)
            },
        )
    };

    if !interactive {
        voxy_common::alloc_scope!("feed::rich_text_label");
        let size = galley.size();
        let (_, rect) = ui.allocate_space(size);
        if ui.is_rect_visible(rect) {
            let pos = rect.min - galley.rect.min.to_vec2();
            ui.painter().galley(pos, galley, theme.text_primary);
        }
        return;
    }

    if !has_mention {
        voxy_common::alloc_scope!("feed::rich_text_label");
        ui.add(Label::new(WidgetText::Galley(galley)).selectable(true));
        return;
    }

    voxy_common::alloc_scope!("feed::rich_text_label");
    let resp = ui.add(
        Label::new(WidgetText::Galley(Arc::clone(&galley)))
            .sense(Sense::click())
            .selectable(true),
    );
    let Some(pointer) = resp.hover_pos() else {
        return;
    };
    let spans = cached_spans.as_deref().unwrap_or(&[]);
    let origin = (resp.rect.min - galley.rect.min.to_vec2()).to_vec2();
    let Some(hit) = mention::span_at(&galley, spans, pointer.to_vec2() - origin) else {
        return;
    };
    let span = &spans[hit];

    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    for rect in mention::span_rects(&galley, span) {
        ui.painter().rect_filled(
            rect.translate(origin).expand2(Vec2::new(2.0, 0.0)),
            CornerRadius::same(4),
            theme.accent.linear_multiply(0.18),
        );
    }
    if resp.clicked() {
        let handle = span.handle_str(text);
        let center = span_center(&galley, span, origin);
        if mention::is_literal_me(handle) {
            let mut own_username = StackStr::<64>::new();
            let _ = write!(own_username, "{}", dm.auth().profile.username.as_str());
            dm.inspect_user_at(own_username.as_str(), Some([center.x, center.y]));
        } else {
            dm.inspect_user_at(handle, Some([center.x, center.y]));
        }
    }
}

fn span_center(galley: &egui::Galley, span: &mention::MentionSpan, origin: Vec2) -> Pos2 {
    let rects = mention::span_rects(galley, span);
    let center = rects.first().map_or(Pos2::ZERO, |r| r.center());
    center + origin
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Id, PointerButton, RawInput, pos2, vec2};
    use lib_protocol::identifiers::{IdUuid, MessageId};

    fn message(text: &str) -> ChatMessageItem {
        ChatMessageItem {
            id: MessageId::from_u128(77),
            author: "тест".into(),
            is_own: false,
            text: text.into(),
            timestamp: "сейчас".into(),
            attachment: None,
            reactions: Vec::new(),
            rev: 1,
        }
    }

    struct Harness {
        ctx: Context,
        state: ChatsScreenState,
        dm: DataManager,
        theme: VoxyTheme,
        msg: ChatMessageItem,
        offset: f32,
    }

    impl Harness {
        fn new() -> Self {
            Self {
                ctx: Context::default(),
                state: ChatsScreenState::default(),
                dm: DataManager::default(),
                theme: VoxyTheme::espresso(),
                msg: message("привет, это сообщение"),
                offset: 0.0,
            }
        }

        /// Кадр: (прямоугольник пузыря, число фигур).
        fn frame(&mut self, events: Vec<Event>) -> (Rect, usize) {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let Self {
                ctx,
                state,
                dm,
                theme,
                msg,
                offset,
            } = self;
            let mut rect = Rect::NOTHING;
            let out = ctx.run_ui(raw, |ui| {
                let feed = FeedInput {
                    snap: PointerSnapshot::read(ui.ctx()),
                    owner: Id::new("feed"),
                    pass: ui.ctx().cumulative_pass_nr(),
                    facts: voxy_dock::panel_cache::read_frame_facts(ui.ctx(), false),
                    style_sig: bubble_style_sig(theme, 0),
                };
                ui.set_max_width(500.0);
                ui.add_space(*offset);
                draw_message_bubble(ui, state, dm, msg, theme, Some(&feed), 0.0);
                rect = ui.min_rect();
            });
            let shapes = out.shapes.len();
            out.drop_without_applying_deltas();
            (rect, shapes)
        }

        fn warm(&mut self) -> Rect {
            self.frame(Vec::new());
            self.frame(Vec::new()).0
        }
    }

    fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        }
    }

    fn secondary_click(pos: Pos2) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            button(pos, PointerButton::Secondary, true),
            button(pos, PointerButton::Secondary, false),
        ]
    }

    fn tap(pos: Pos2) -> Vec<Event> {
        let touch = |phase| Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(1),
            phase,
            pos,
            force: None,
        };
        vec![
            touch(egui::TouchPhase::Start),
            Event::PointerMoved(pos),
            button(pos, PointerButton::Primary, true),
            touch(egui::TouchPhase::End),
            button(pos, PointerButton::Primary, false),
        ]
    }

    #[test]
    fn right_click_on_a_bubble_opens_the_reactions_window_for_that_message() {
        let mut h = Harness::new();
        let rect = h.warm();
        assert!(!h.state.reactions.is_open());
        h.frame(secondary_click(rect.center()));
        assert!(h.state.reactions.is_open_for(&h.msg.id));
    }

    #[test]
    fn a_touch_tap_opens_it_and_a_second_tap_closes_it() {
        let mut h = Harness::new();
        let rect = h.warm();
        h.frame(tap(rect.center()));
        assert!(h.state.reactions.is_open_for(&h.msg.id), "тап открывает");
        h.frame(tap(rect.center()));
        assert!(
            !h.state.reactions.is_open(),
            "повторный тап по пузырю закрывает"
        );
    }

    #[test]
    fn a_plain_mouse_click_on_a_bubble_does_not_open_it() {
        let mut h = Harness::new();
        let rect = h.warm();
        let pos = rect.center();
        h.frame(vec![
            Event::PointerMoved(pos),
            button(pos, PointerButton::Primary, true),
            button(pos, PointerButton::Primary, false),
        ]);
        assert!(!h.state.reactions.is_open());
    }

    #[test]
    fn a_right_click_beside_the_bubble_does_nothing() {
        let mut h = Harness::new();
        let rect = h.warm();
        h.frame(secondary_click(pos2(
            rect.min.x - 20.0,
            rect.center().y + 300.0,
        )));
        assert!(!h.state.reactions.is_open());
    }

    /// Раньше под каждым пузырём рисовалась полоска из пяти иконок реакций: теперь её нет.
    #[test]
    fn a_bubble_without_reactions_draws_no_reaction_strip() {
        let mut h = Harness::new();
        h.warm();
        let (_, plain) = h.frame(Vec::new());
        // Только фон, текст и, возможно, обводка — заведомо меньше прежних 5 иконок + плашек.
        assert!(plain <= 4, "лишние фигуры в пузыре: {plain}");
    }

    #[test]
    fn the_measure_pass_never_opens_a_window() {
        let mut h = Harness::new();
        let rect = h.warm();
        let pos = rect.center();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            events: secondary_click(pos),
            ..Default::default()
        };
        let Harness {
            ctx,
            state,
            dm,
            theme,
            msg,
            ..
        } = &mut h;
        let out = ctx.run_ui(raw, |ui| {
            draw_message_bubble(ui, state, dm, msg, theme, None, 0.0);
        });
        out.drop_without_applying_deltas();
        assert!(!h.state.reactions.is_open());
    }

    // -- кэш геометрии пузыря -----------------------------------------------------------------

    fn far() -> Event {
        Event::PointerMoved(pos2(790.0, 590.0))
    }

    fn stats(h: &mut Harness) -> voxy_dock::panel_cache::CacheStats {
        h.dm.bubble_cache().stats()
    }

    /// Выходные фигуры кадра (без размеров экрана и прочего) — для сравнения кадров.
    fn shapes_of(h: &mut Harness, events: Vec<Event>) -> Vec<egui::epaint::ClippedShape> {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let Harness {
            ctx,
            state,
            dm,
            theme,
            msg,
            offset,
        } = h;
        let out = ctx.run_ui(raw, |ui| {
            let feed = FeedInput {
                snap: PointerSnapshot::read(ui.ctx()),
                owner: Id::new("feed"),
                pass: ui.ctx().cumulative_pass_nr(),
                facts: voxy_dock::panel_cache::read_frame_facts(ui.ctx(), false),
                style_sig: bubble_style_sig(theme, 0),
            };
            ui.set_max_width(500.0);
            ui.add_space(*offset);
            draw_message_bubble(ui, state, dm, msg, theme, Some(&feed), 0.0);
        });
        let shapes = out.shapes.clone();
        out.drop_without_applying_deltas();
        shapes
    }

    #[test]
    fn an_untouched_bubble_is_replayed_with_identical_geometry() {
        let mut h = Harness::new();
        shapes_of(&mut h, vec![far()]);
        let fresh = shapes_of(&mut h, vec![far()]);
        let before = stats(&mut h);
        let replayed = shapes_of(&mut h, vec![far()]);
        let after = stats(&mut h);
        assert!(after.replays > before.replays, "кадр воспроизведён из кэша");
        assert!(
            replayed == fresh,
            "геометрия воспроизведения совпадает с отрисовкой"
        );
    }

    #[test]
    fn a_replayed_bubble_moves_with_the_feed_like_a_freshly_drawn_one() {
        let mut h = Harness::new();
        shapes_of(&mut h, vec![far()]);
        shapes_of(&mut h, vec![far()]);
        h.offset = 57.0;
        let replayed = shapes_of(&mut h, vec![far()]);
        assert!(h.dm.bubble_cache().stats().replays > 0);
        // Эталон: тот же пузырь на той же позиции без кэша (другой контекст, свежий кэш).
        let mut reference = Harness::new();
        reference.offset = 57.0;
        let fresh = shapes_of(&mut reference, vec![far()]);
        assert!(
            replayed == fresh,
            "сдвинутая копия совпадает с честной отрисовкой"
        );
    }

    #[test]
    fn editing_the_message_or_changing_the_theme_redraws() {
        let mut h = Harness::new();
        shapes_of(&mut h, vec![far()]);
        shapes_of(&mut h, vec![far()]);
        let replays = stats(&mut h).replays;
        h.msg.text = "другой текст".into();
        h.msg.rev += 1;
        let edited = shapes_of(&mut h, vec![far()]);
        assert_eq!(
            stats(&mut h).replays,
            replays,
            "новая ревизия — перерисовка"
        );
        let again = shapes_of(&mut h, vec![far()]);
        assert!(again == edited, "новая версия воспроизводится дальше");
        assert!(stats(&mut h).replays > replays);

        let replays = stats(&mut h).replays;
        h.theme = VoxyTheme::warm_linen();
        shapes_of(&mut h, vec![far()]);
        assert_eq!(stats(&mut h).replays, replays, "смена темы — перерисовка");
    }

    #[test]
    fn pointer_over_the_bubble_and_clicks_redraw_it() {
        let mut h = Harness::new();
        let rect = h.warm();
        shapes_of(&mut h, vec![far()]);
        shapes_of(&mut h, vec![far()]);
        let replays = stats(&mut h).replays;
        shapes_of(&mut h, vec![Event::PointerMoved(rect.center())]);
        assert_eq!(
            stats(&mut h).replays,
            replays,
            "указатель над пузырём — перерисовка"
        );
        shapes_of(&mut h, vec![far()]);
        assert_eq!(stats(&mut h).replays, replays + 1);
        // ПКМ по пузырю открывает окно и в замороженном кадре, и после: ввод будит всех.
        h.frame(secondary_click(rect.center()));
        assert!(h.state.reactions.is_open_for(&h.msg.id));
    }

    #[test]
    fn a_partly_clipped_bubble_is_never_stored() {
        let mut h = Harness::new();
        let raw = || RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            ..Default::default()
        };
        for _ in 0..3 {
            let Harness {
                ctx,
                state,
                dm,
                theme,
                msg,
                ..
            } = &mut h;
            let out = ctx.run_ui(raw(), |ui| {
                // Область просмотра режет пузырь: часть виджетов не нарисуется.
                ui.set_clip_rect(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 12.0)));
                let feed = FeedInput {
                    snap: PointerSnapshot::read(ui.ctx()),
                    owner: Id::new("feed"),
                    pass: ui.ctx().cumulative_pass_nr(),
                    facts: voxy_dock::panel_cache::read_frame_facts(ui.ctx(), false),
                    style_sig: bubble_style_sig(theme, 0),
                };
                draw_message_bubble(ui, state, dm, msg, theme, Some(&feed), 0.0);
            });
            out.drop_without_applying_deltas();
        }
        assert_eq!(h.dm.bubble_cache().stats().stores, 0);
    }

    #[test]
    fn file_messages_are_not_cached() {
        let mut h = Harness::new();
        h.msg.attachment = Some(crate::voxy_ui::data::types::MessageAttachment::File {
            name: "doc.pdf".into(),
            size_label: "1 МБ".into(),
        });
        for _ in 0..3 {
            shapes_of(&mut h, vec![far()]);
        }
        assert_eq!(stats(&mut h).stores, 0);
    }
}

#[cfg(test)]
mod width_snap_tests {
    use super::*;

    #[test]
    fn wide_panes_always_use_the_max_width() {
        for w in [667.0, 700.0, 1200.0, 4000.0] {
            assert_eq!(snap_bubble_width(w), 480.0, "w={w}");
        }
    }

    #[test]
    fn resize_sweep_produces_at_most_four_widths() {
        let mut distinct = std::collections::BTreeSet::new();
        for px in 100..1400 {
            distinct.insert(snap_bubble_width(px as f32).to_bits());
        }
        assert_eq!(distinct.len(), BUBBLE_WIDTH_LEVELS.len());
    }

    #[test]
    fn width_is_monotonic_and_changes_only_at_three_thresholds() {
        let mut prev = snap_bubble_width(100.0);
        let mut changes = 0;
        for px in 101..1400 {
            let w = snap_bubble_width(px as f32);
            assert!(w >= prev);
            if w != prev {
                changes += 1;
            }
            prev = w;
        }
        assert_eq!(changes, 3);
    }

    #[test]
    fn never_below_the_minimum() {
        assert_eq!(snap_bubble_width(10.0), 200.0);
    }

    #[test]
    fn growth_waits_for_the_end_of_a_drag_but_shrinking_does_not() {
        // 300 → панель выросла до уровня 400, но тянут разделитель: остаёмся на 300.
        assert_eq!(settle_bubble_width(Some(300.0), 600.0, true), 300.0);
        // Отпустили — один перескок.
        assert_eq!(settle_bubble_width(Some(300.0), 600.0, false), 400.0);
        // Сужение применяется сразу, даже во время перетаскивания.
        assert_eq!(settle_bubble_width(Some(400.0), 500.0, true), 300.0);
    }

    #[test]
    fn hysteresis_prevents_flipping_around_a_threshold() {
        // Порог 400 ↔ available 555.6. Чуть выше порога роста ещё нет, с запасом — есть.
        assert_eq!(settle_bubble_width(Some(300.0), 560.0, false), 300.0);
        assert_eq!(settle_bubble_width(Some(300.0), 580.0, false), 400.0);
        // А с уровня 400 вниз — сразу под порогом.
        assert_eq!(settle_bubble_width(Some(400.0), 550.0, false), 300.0);
    }
}
