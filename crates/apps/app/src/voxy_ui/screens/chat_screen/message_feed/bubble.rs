use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{WaveformStyle, voxy_audio_waveform};
use crate::voxy_ui::theme::VoxyTheme;
use crate::voxy_ui::{
    ChatMessageItem, ChatsScreenState, DataManager, MessageAttachment, ReactionKind,
};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Label, Layout, Margin, Pos2,
    Rect, Response, RichText, Sense, Stroke, StrokeKind, TextFormat, Ui, Vec2, WidgetText,
};
use std::sync::Arc;
use voxy_common::components::text::mention::{self, MentionStyle};

pub fn draw_message_bubble(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    msg: &ChatMessageItem,
    theme: &VoxyTheme,
) -> Option<ReactionKind> {
    voxy_common::alloc_scope!("feed::bubble");
    let mut toggled_kind = None;
    let max_bubble_w = (ui.available_width() * 0.72).clamp(200.0, 480.0);
    let align = if msg.is_own { Align::Max } else { Align::Min };

    ui.with_layout(Layout::top_down(align), |ui| {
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

        // Reaction picker strip
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for kind in ReactionKind::ALL {
                let (r_rect, r_resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                if r_resp.hovered() {
                    ui.painter()
                        .rect_filled(r_rect, CornerRadius::same(10), theme.bg_hover);
                }
                let visual = kind.visual(theme);
                paint_icon(ui.painter(), r_rect.shrink(4.0), visual.icon, visual.accent);
                if r_resp.clicked() {
                    toggled_kind = Some(kind);
                }
            }
        });
        ui.add_space(2.0);

        let mut open_file_pair: Option<(String, String)> = None;

        Frame::new()
            .fill(fill)
            .stroke(stroke)
            .corner_radius(rounding)
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_max_width(max_bubble_w);

                if !msg.is_own {
                    ui.label(
                        RichText::new(&msg.author)
                            .strong()
                            .size(11.5)
                            .color(theme.accent_muted),
                    );
                    ui.add_space(1.0);
                }

                render_rich_message_text(ui, dm, msg, theme);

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
                                        let (p_rect, p_resp) = ui
                                            .allocate_exact_size(Vec2::splat(26.0), Sense::click());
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
                                        if p_resp.clicked() {
                                            state.playing_voice_msg_id =
                                                if is_playing { None } else { Some(msg.id) };
                                        }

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

                                        ui.label(
                                            RichText::new(format!("0:{duration_secs:02}"))
                                                .monospace()
                                                .size(10.5)
                                                .color(theme.text_muted),
                                        );
                                    });
                                });
                        }
                        MessageAttachment::File { name, size_label } => {
                            let (f_rect, f_resp) = ui.allocate_exact_size(
                                Vec2::new((max_bubble_w - 24.0).clamp(160.0, 280.0), 40.0),
                                Sense::click(),
                            );
                            if ui.is_rect_visible(f_rect) {
                                let p = ui.painter();
                                p.rect_filled(
                                    f_rect,
                                    CornerRadius::same(8),
                                    if f_resp.hovered() {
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
                                    name,
                                    FontId::proportional(12.0),
                                    theme.text_highlight,
                                );
                                p.text(
                                    Pos2::new(f_rect.left() + 34.0, f_rect.top() + 23.0),
                                    Align2::LEFT_TOP,
                                    format!("{size_label} • Открыть предпросмотр"),
                                    FontId::proportional(10.5),
                                    theme.accent_light,
                                );
                            }
                            if f_resp.clicked() {
                                open_file_pair = Some((name.clone(), size_label.clone()));
                            }
                        }
                    }
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    for &(kind, count, mine) in &msg.reactions {
                        if super::reactions::draw_reaction_pill(
                            ui, kind, count, mine, msg.is_own, theme,
                        )
                        .clicked()
                        {
                            toggled_kind = Some(kind);
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(&msg.timestamp)
                                .size(10.0)
                                .color(if msg.is_own {
                                    theme.accent_muted
                                } else {
                                    theme.text_muted
                                }),
                        );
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
    });

    toggled_kind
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
        match dm.delivery_state(conv, id) {
            Some(DeliveryState::Saving) => {
                ui.label(RichText::new("Сохранение…").small().color(theme.text_muted));
            }
            Some(DeliveryState::Pending) => {
                ui.label(
                    RichText::new("Ожидает принятия сервером…")
                        .small()
                        .color(theme.text_muted),
                );
            }
            Some(DeliveryState::Failed(error)) => {
                ui.label(RichText::new(&**error).small().color(theme.text_muted));
                retry = ui.small_button("Повторить отправку").clicked();
            }
            Some(DeliveryState::Accepted) => {
                ui.label(
                    RichText::new("Принято сервером")
                        .small()
                        .color(theme.text_muted),
                );
            }
            None => {}
        }
    });
    if retry {
        dm.retry_message(conv, id);
    }
}

/// Подпись цветов темы, от которых зависит раскладка текста (часть ключа кэша).
fn text_theme_sig(theme: &VoxyTheme) -> u32 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    for color in [
        theme.text_primary,
        theme.status_online,
        theme.accent_light,
    ] {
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

/// Текст сообщения одним блоком. Раскладка берётся из кэша по `(id, rev)`; упоминания —
/// секции того же `LayoutJob`, поэтому сообщение остаётся единым текстом (переносы строк и
/// пробелы сохраняются), а клик и подсветка определяются по раскладке.
pub fn render_rich_message_text(
    ui: &mut Ui,
    dm: &mut DataManager,
    msg: &ChatMessageItem,
    theme: &VoxyTheme,
) {
    voxy_common::alloc_scope!("feed::rich_text");
    let text = msg.text.as_str();
    let has_mention = mention::has_mention(text);

    let galley = dm.message_galley(
        ui.ctx(),
        msg,
        text_theme_sig(theme),
        ui.available_width(),
        |wrap, username| {
            let my_handle = username.trim().trim_start_matches('@').to_lowercase();
            let style = MentionStyle {
                plain: message_text_format(theme.text_primary),
                me: message_text_format(theme.status_online),
                other: message_text_format(theme.accent_light),
            };
            let spans = mention::find_mentions(text);
            mention::build_job(text, &spans, &style, &my_handle, wrap)
        },
    );

    if !has_mention {
        ui.add(Label::new(WidgetText::Galley(galley)));
        return;
    }

    let resp = ui.add(Label::new(WidgetText::Galley(Arc::clone(&galley))).sense(Sense::click()));
    let Some(pointer) = resp.hover_pos() else {
        return;
    };
    // Разбор упоминаний нужен только пока указатель над сообщением с упоминанием.
    let spans = mention::find_mentions(text);
    let origin = (resp.rect.min - galley.rect.min.to_vec2()).to_vec2();
    let Some(hit) = mention::span_at(&galley, &spans, pointer.to_vec2() - origin) else {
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
        let target = if mention::is_literal_me(handle) {
            dm.auth().profile.username.clone()
        } else {
            handle.to_string()
        };
        let center = span_center(&galley, span, origin);
        dm.inspect_user_at(&target, Some([center.x, center.y]));
    }
}

fn span_center(galley: &egui::Galley, span: &mention::MentionSpan, origin: Vec2) -> Pos2 {
    let rects = mention::span_rects(galley, span);
    let center = rects.first().map_or(Pos2::ZERO, |r| r.center());
    center + origin
}
