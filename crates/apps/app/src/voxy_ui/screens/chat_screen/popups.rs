use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, voxy_presence_avatar, voxy_status_tag,
};
use crate::voxy_ui::theme::Palette;
use crate::voxy_ui::{DataManager, VoxyTheme};

pub fn show_in_screen_user_popup(
    ui: &mut Ui,
    state: &mut super::ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
) {
    voxy_common::alloc_scope!("chat::user_popup");
    let Some(mut popup) = dm.ui().inspected_user.clone() else {
        return;
    };

    let mut close_popup = false;
    let mut jump_to_chat_id: Option<u64> = None;

    let left_pad = popup
        .anchor_pos
        .map(|[ax, _]| {
            (ax - ui.min_rect().left() - 120.0).clamp(0.0, (ui.available_width() - 320.0).max(0.0))
        })
        .unwrap_or(0.0);

    ui.horizontal(|ui| {
        if left_pad > 0.0 {
            ui.add_space(left_pad);
        }
        Frame::new()
            .fill(theme.bg_surface)
            .stroke(Stroke::new(1.5, theme.accent))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_max_width(320.0);

                ui.horizontal(|ui| {
                    voxy_presence_avatar(ui, &popup.initials, 38.0, PresenceStatus::Online);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&popup.name)
                                .strong()
                                .size(14.0)
                                .color(theme.text_highlight),
                        );
                        ui.label(
                            RichText::new(&popup.username)
                                .size(11.5)
                                .color(theme.accent_light),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(VoxyButton::new("Закрыть").ghost().small()).clicked() {
                            close_popup = true;
                        }
                    });
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let target_cid = dm.open_or_create_chat_for_user(&popup.name);
                    let already_in_chat = dm.chats().selected_chat_id == Some(target_cid);
                    if ui
                        .add(
                            VoxyButton::new("Открыть чат")
                                .primary()
                                .small()
                                .enabled(!already_in_chat),
                        )
                        .clicked()
                        && !already_in_chat
                    {
                        jump_to_chat_id = Some(target_cid);
                    }
                    let det_lbl = if popup.detailed_open {
                        "Скрыть детали"
                    } else {
                        "О человеке"
                    };
                    if ui.add(VoxyButton::new(det_lbl).small()).clicked() {
                        popup.detailed_open = !popup.detailed_open;
                    }
                });

                ui.add_space(6.0);
                let note_entry = dm.ui().user_notes.entry(popup.name.clone()).or_default();
                ui.add(
                    egui::TextEdit::multiline(note_entry)
                        .desired_rows(2)
                        .desired_width(ui.available_width())
                        .hint_text("Заметка о пользователе..."),
                );

                if popup.detailed_open {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "Роль: {} • Статус: {}",
                            popup.role, popup.status_text
                        ))
                        .size(11.5)
                        .color(theme.text_muted),
                    );
                }
            });
    });

    if let Some(cid) = jump_to_chat_id {
        dm.ui().inspected_user = None;
        state.open_chat_from_mention = Some(cid);
    } else if close_popup {
        dm.ui().inspected_user = None;
    } else {
        dm.ui().inspected_user = Some(popup);
    }
}

/// Попап-предпросмотр фото и видео поверх текущего экрана (без блокировок контекста)
pub fn show_video_overlay_in_screen(ui: &mut Ui, dm: &mut DataManager, theme: &VoxyTheme) {
    let mut close_media = false;
    if let Some(preview) = dm.ui().file_preview.as_mut() {
        match preview.kind {
            crate::voxy_ui::PreviewMediaKind::Video => {
                if preview.video_playing {
                    let dt = ui.input(|i| i.unstable_dt).clamp(0.005, 0.05);
                    preview.video_progress = (preview.video_progress + dt * 0.08) % 1.0;
                }

                Frame::new()
                    .fill(theme.bg_surface)
                    .stroke(Stroke::new(1.5, theme.accent))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_max_height(96.0);

                        ui.horizontal(|ui| {
                            voxy_status_tag(ui, "VIDEO", theme.accent);
                            ui.label(
                                RichText::new(&preview.file_name)
                                    .strong()
                                    .size(12.5)
                                    .color(theme.text_highlight),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add(VoxyButton::new("Закрыть").ghost().small()).clicked()
                                {
                                    close_media = true;
                                }
                            });
                        });

                        ui.add_space(6.0);
                        let (vid_r, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 110.0),
                            Sense::hover(),
                        );
                        let p = ui.painter();
                        p.rect_filled(vid_r, CornerRadius::same(8), theme.bg_canvas);
                        let scan_x = vid_r.left() + vid_r.width() * preview.video_progress;
                        p.line_segment(
                            [
                                Pos2::new(scan_x, vid_r.top() + 8.0),
                                Pos2::new(scan_x, vid_r.bottom() - 8.0),
                            ],
                            Stroke::new(2.0, Palette::GREEN_ALPHA_35),
                        );
                        p.text(
                            vid_r.center(),
                            Align2::CENTER_CENTER,
                            &preview.text_body,
                            FontId::proportional(12.0),
                            theme.text_primary,
                        );

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let play_lbl = if preview.video_playing {
                                "Пауза"
                            } else {
                                "Играть"
                            };
                            if ui
                                .add(VoxyButton::new(play_lbl).primary().small())
                                .clicked()
                            {
                                preview.video_playing = !preview.video_playing;
                            }
                            let (bar_r, _) = ui.allocate_exact_size(
                                Vec2::new((ui.available_width() - 64.0).max(60.0), 6.0),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(
                                bar_r,
                                CornerRadius::same(3),
                                theme.bg_element,
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    bar_r.min,
                                    Vec2::new(
                                        bar_r.width() * preview.video_progress,
                                        bar_r.height(),
                                    ),
                                ),
                                CornerRadius::same(3),
                                theme.accent,
                            );
                        });
                    });
            }
            crate::voxy_ui::PreviewMediaKind::Image => {
                Frame::new()
                    .fill(theme.bg_surface)
                    .stroke(Stroke::new(1.5, theme.accent))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());

                        ui.horizontal(|ui| {
                            voxy_status_tag(ui, "IMAGE", theme.accent);
                            ui.label(
                                RichText::new(&preview.file_name)
                                    .strong()
                                    .size(12.5)
                                    .color(theme.text_highlight),
                            );
                            if ui.add(VoxyButton::new("-").small()).clicked() {
                                preview.image_zoom = (preview.image_zoom - 0.25).max(0.5);
                            }
                            ui.label(
                                RichText::new(format!("{:.0}%", preview.image_zoom * 100.0))
                                    .monospace()
                                    .size(11.0),
                            );
                            if ui.add(VoxyButton::new("+").small()).clicked() {
                                preview.image_zoom = (preview.image_zoom + 0.25).min(2.5);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add(VoxyButton::new("Закрыть").ghost().small()).clicked()
                                {
                                    close_media = true;
                                }
                            });
                        });

                        ui.add_space(6.0);
                        ScrollArea::horizontal()
                            .id_salt(("popup_image_scroll", ui.id()))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let w =
                                    (ui.available_width() - 8.0).max(200.0) * preview.image_zoom;
                                let h = (w * 0.42).clamp(110.0, 220.0);
                                let (img_r, _) =
                                    ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                                let p = ui.painter();
                                p.rect_filled(img_r, CornerRadius::same(8), theme.bg_canvas);
                                p.rect_stroke(
                                    img_r,
                                    CornerRadius::same(8),
                                    Stroke::new(1.0, theme.accent),
                                    StrokeKind::Inside,
                                );
                                p.text(
                                    img_r.center(),
                                    Align2::CENTER_CENTER,
                                    &preview.text_body,
                                    FontId::proportional(12.0),
                                    theme.text_highlight,
                                );
                            });
                    });
            }
            crate::voxy_ui::PreviewMediaKind::Text => {}
        }
    }

    if close_media {
        dm.ui().file_preview = None;
    }
}

/// Попап «О группе» поверх текущего экрана (без перестроения сетки окон)
pub fn show_group_profile_overlay_in_screen(ui: &mut Ui, dm: &mut DataManager, theme: &VoxyTheme) {
    let Some(gid) = dm.ui().group_profile_overlay_chat_id else {
        return;
    };
    let Some(chat) = dm.chats().chats.iter().find(|c| c.id == gid).cloned() else {
        dm.ui().group_profile_overlay_chat_id = None;
        return;
    };

    let mut close_group = false;
    Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.5, theme.accent))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                voxy_status_tag(ui, "ГРУППА", theme.accent);
                ui.label(
                    RichText::new(&chat.title)
                        .strong()
                        .size(14.5)
                        .color(theme.text_highlight),
                );
                ui.label(
                    RichText::new(format!("• {} участников", chat.members.len()))
                        .size(11.5)
                        .color(theme.text_muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(VoxyButton::new("Закрыть").ghost().small()).clicked() {
                        close_group = true;
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(&chat.description)
                    .size(12.0)
                    .color(theme.text_primary),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                for m in &chat.members {
                    voxy_status_tag(
                        ui,
                        &format!("{} ({})", m.name, m.role),
                        if m.online {
                            theme.status_online
                        } else {
                            theme.text_muted
                        },
                    );
                }
            });
        });

    if close_group {
        dm.ui().group_profile_overlay_chat_id = None;
    }
}

/// Попап звонка поверх чата с кнопкой «Свернуть звонок» для возврата в чат
pub fn show_call_popup_over_chat(ui: &mut Ui, dm: &mut DataManager, theme: &VoxyTheme) {
    if !dm.call().call.active || !dm.call().call.overlay_over_chat {
        return;
    }

    let now = ui.input(|i| i.time);
    let elapsed = (now - dm.call().call.started_at).max(0.0) as u64;
    let mins = elapsed / 60;
    let secs = elapsed % 60;
    let speaker_now = dm.call().current_speaker_name(now);

    let mut minimize_call = false;
    let mut hangup_call = false;

    Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.5, theme.accent))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                paint_icon(ui.painter(), ic_r, VoxyIcon::Phone, theme.status_online);
                ui.label(
                    RichText::new(format!("Звонок: {}", dm.call().call.peer_name))
                        .strong()
                        .size(14.0)
                        .color(theme.text_highlight),
                );
                voxy_status_tag(ui, &format!("{mins:02}:{secs:02}"), theme.status_online);
                if let Some(spk) = &speaker_now {
                    ui.label(
                        RichText::new(format!("говорит: {spk}"))
                            .size(11.5)
                            .color(theme.accent_light),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(VoxyButton::new("Завершить").danger().small())
                        .clicked()
                    {
                        hangup_call = true;
                    }
                    if ui.add(VoxyButton::new("Свернуть звонок").small()).clicked() {
                        minimize_call = true;
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                for (idx, p) in dm.call().call.participants.iter().enumerate() {
                    let is_spk = speaker_now.as_deref() == Some(p.as_str());
                    let init: String = p
                        .split_whitespace()
                        .filter_map(|w| w.chars().next())
                        .take(2)
                        .collect::<String>()
                        .to_uppercase();
                    ui.horizontal(|ui| {
                        voxy_presence_avatar(
                            ui,
                            &init,
                            24.0,
                            if is_spk {
                                PresenceStatus::Speaking
                            } else {
                                PresenceStatus::Online
                            },
                        );
                        ui.label(RichText::new(p).size(11.5).strong().color(if is_spk {
                            theme.accent_light
                        } else {
                            theme.text_primary
                        }));
                        let _ = idx;
                    });
                }
            });
        });

    if minimize_call {
        dm.call().call.overlay_over_chat = false;
    } else if hangup_call {
        dm.end_call();
    }
}

pub fn show_active_call_top_pill(
    ui: &mut Ui,
    state: &mut super::ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
) {
    voxy_common::alloc_scope!("chat::call_pill");
    if !dm.call().call.active {
        return;
    }

    let now = ui.input(|i| i.time);
    let elapsed = (now - dm.call().call.started_at).max(0.0) as u64;
    let mins = elapsed / 60;
    let secs = elapsed % 60;
    let speaker_now = dm.call().current_speaker_name(now);

    let pill_resp = Frame::new()
        .fill(Color32::from_rgb(0x1b, 0x33, 0x26))
        .stroke(Stroke::new(1.0, theme.accent))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                paint_icon(ui.painter(), ic_r, VoxyIcon::Phone, theme.status_online);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!("Звонок: {}", dm.call().call.peer_name))
                            .strong()
                            .size(12.5)
                            .color(theme.text_highlight),
                    );
                    if let Some(spk) = &speaker_now {
                        ui.label(
                            RichText::new(format!("{mins:02}:{secs:02} • говорит: {spk}"))
                                .size(10.5)
                                .color(theme.accent_light),
                        );
                    } else {
                        ui.label(
                            RichText::new(format!("{mins:02}:{secs:02}"))
                                .size(10.5)
                                .color(theme.accent_light),
                        );
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(VoxyButton::new("Сброс").danger().small()).clicked() {
                        dm.end_call();
                        state.reset_call_requested = true;
                    }
                });
            });
        })
        .response
        .interact(Sense::click());

    if pill_resp.clicked() {
        state.open_call_screen_requested = true;
    }
    ui.add_space(8.0);
}
