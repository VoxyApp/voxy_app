use lib_protocol::identifiers::MessageId;
use lib_utils::time::Duration;

use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    PresenceStatus, TransferState, VoxyButton, VoxyTextInput, WaveformStyle, voxy_audio_waveform,
    voxy_presence_avatar, voxy_status_tag,
};
use crate::voxy_ui::data_manager::{
    BottomNavTab, ChatMessageItem, ChatPreview, ChatTab, ConvKey, DataManager, MessageAttachment,
    PreviewMediaKind, ReactionKind, ReadReceipt, SearchContext, ServerChannelKind, ViewFrame,
    ViewKey, ViewReport,
};
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

pub struct ChatsScreenState {
    pub active_filter: ChatTab,
    pub active_nav: BottomNavTab,
    pub selected_chat_id: Option<u64>,
    pub main_chats_selected_id: Option<u64>,
    pub narrow_dialog_open: bool,
    pub attach_menu_open: bool,
    pub attach_menu_chat_id: Option<u64>,
    pub staged_files: Vec<(String, String)>,
    pub draft_message: String,
    pub playing_voice_msg_id: Option<MessageId>,
    pub open_settings_requested: bool,
    pub requested_search_context: Option<SearchContext>,
    pub open_group_profile_id: Option<u64>,
    pub start_call_for_chat: Option<(u64, String)>,
    pub start_server_call: Option<(u64, String)>,
    pub open_call_screen_requested: bool,
    pub open_chat_from_mention: Option<u64>,
    pub reactions_open_msg_id: Option<MessageId>,
    pub reactions_popup_pos: Option<Pos2>,
    pub last_feed_offset_y: f32,
    pub reset_call_requested: bool,
}

impl Default for ChatsScreenState {
    fn default() -> Self {
        Self {
            active_filter: ChatTab::All,
            active_nav: BottomNavTab::Chats,
            selected_chat_id: None,
            main_chats_selected_id: None,
            narrow_dialog_open: false,
            attach_menu_open: false,
            attach_menu_chat_id: None,
            staged_files: Vec::new(),
            draft_message: String::new(),
            playing_voice_msg_id: None,
            open_settings_requested: false,
            requested_search_context: None,
            open_group_profile_id: None,
            start_call_for_chat: None,
            start_server_call: None,
            open_call_screen_requested: false,
            open_chat_from_mention: None,
            reactions_open_msg_id: None,
            reactions_popup_pos: None,
            last_feed_offset_y: 0.0,
            reset_call_requested: false,
        }
    }
}

fn paint_typing_dots(ui: &mut Ui, color: Color32) {
    let t = ui.input(|i| i.time) as f32;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(26.0, 14.0), Sense::hover());
    let painter = ui.painter();
    for idx in 0..3 {
        let phase = t * 5.2 - (idx as f32) * 0.75;
        let bounce = phase.sin().max(0.0);
        let alpha = (0.4 + 0.6 * bounce).clamp(0.0, 1.0);
        let x = rect.left() + 4.0 + (idx as f32) * 8.0;
        let y = rect.center().y + 1.5 - bounce * 3.5;
        painter.circle_filled(Pos2::new(x, y), 2.1, color.linear_multiply(alpha));
    }
}

pub fn show_chats_screen(ui: &mut Ui, state: &mut ChatsScreenState, dm: &mut DataManager) {
    let theme = VoxyTheme::current(ui);
    state.selected_chat_id = state.main_chats_selected_id;

    let has_inline_preview = dm
        .file_preview
        .as_ref()
        .map(|p| matches!(p.kind, PreviewMediaKind::Text))
        .unwrap_or(false);

    ui.set_clip_rect(ui.max_rect());
    Frame::new()
        .fill(theme.bg_canvas)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let total_w = ui.available_width();
            let total_h = ui.available_height();

            let avail_h = ui.available_height().max(120.0);
            let _ = has_inline_preview;
            let preview_w = 0.0;
            let main_w = if preview_w > 0.0 {
                (total_w - preview_w - 12.0).max(320.0)
            } else {
                total_w
            };

            let show_split = main_w >= 480.0;

            ui.allocate_ui_with_layout(
                Vec2::new(total_w, avail_h),
                Layout::left_to_right(Align::TOP),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    ui.allocate_ui_with_layout(
                        Vec2::new(main_w, avail_h),
                        Layout::left_to_right(Align::TOP),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if show_split {
                                let list_w = if state.active_nav == BottomNavTab::Servers {
                                    if dm.server_list_collapsed {
                                        230.0
                                    } else if main_w < 860.0 {
                                        250.0
                                    } else {
                                        310.0
                                    }
                                } else if main_w < 820.0 {
                                    270.0
                                } else {
                                    320.0
                                };
                                let dialog_w = (main_w - list_w - 10.0).max(240.0);

                                ui.allocate_ui_with_layout(
                                    Vec2::new(list_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        if state.active_nav == BottomNavTab::Servers {
                                            show_servers_list_column(ui, state, dm, &theme, false);
                                        } else {
                                            show_chat_list_column(ui, state, dm, &theme, false);
                                        }
                                    },
                                );
                                ui.allocate_ui_with_layout(
                                    Vec2::new(dialog_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        if state.active_nav == BottomNavTab::Servers {
                                            show_server_channel_dialog_column(
                                                ui, state, dm, &theme, false,
                                            );
                                        } else {
                                            show_active_dialog_column(ui, state, dm, &theme, false);
                                        }
                                    },
                                );
                            } else if state.narrow_dialog_open {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(main_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        if state.active_nav == BottomNavTab::Servers {
                                            show_server_channel_dialog_column(
                                                ui, state, dm, &theme, true,
                                            );
                                        } else {
                                            show_active_dialog_column(ui, state, dm, &theme, true);
                                        }
                                    },
                                );
                            } else {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(main_w, avail_h),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        if state.active_nav == BottomNavTab::Servers {
                                            show_servers_list_column(ui, state, dm, &theme, true);
                                        } else {
                                            show_chat_list_column(ui, state, dm, &theme, true);
                                        }
                                    },
                                );
                            }
                        },
                    );

                    let _ = preview_w;
                },
            );
            let _ = total_h;
        });
}

pub fn show_single_chat_thread_screen(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    chat_id: u64,
) {
    let _pane_r = ui.max_rect();
    let _surf_key = format!("chat_thread_{chat_id}");
    dm.register_embedded_surface(&_surf_key, _pane_r, None);
    let theme = VoxyTheme::current(ui);
    let _ = dm.green_outline_chat_id;
    let prev_selected_chat_id = state.selected_chat_id;
    state.selected_chat_id = Some(chat_id);

    let has_inline_preview = dm
        .file_preview
        .as_ref()
        .map(|p| matches!(p.kind, PreviewMediaKind::Text))
        .unwrap_or(false);

    ui.set_clip_rect(ui.max_rect());
    Frame::new()
        .fill(theme.bg_canvas)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let total_w = ui.available_width();

            let avail_h = ui.available_height().max(120.0);
            let _ = has_inline_preview;
            let preview_w = 0.0;
            let dialog_w = if preview_w > 0.0 {
                (total_w - preview_w - 12.0).max(240.0)
            } else {
                total_w
            };

            ui.allocate_ui_with_layout(
                Vec2::new(total_w, avail_h),
                Layout::left_to_right(Align::TOP),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(dialog_w, avail_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            show_active_dialog_column(ui, state, dm, &theme, false);
                        },
                    );
                    let _ = preview_w;
                },
            );
        });
    state.selected_chat_id = prev_selected_chat_id;
}

fn show_in_screen_user_popup(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
) {
    let Some(mut popup) = dm.inspected_user.clone() else {
        return;
    };

    let mut close_popup = false;
    let mut jump_to_chat_id: Option<u64> = None;

    // Выравниваем карточку рядом с позицией клика (anchor_pos), если она задана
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
                    let already_in_chat = dm.selected_chat_id == Some(target_cid);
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
                let note_entry = dm.user_notes.entry(popup.name.clone()).or_default();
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
        dm.inspected_user = None;
        state.open_chat_from_mention = Some(cid);
    } else if close_popup {
        dm.inspected_user = None;
    } else {
        dm.inspected_user = Some(popup);
    }
}

pub fn show_embedded_file_preview_pane(_ui: &mut Ui, _dm: &mut DataManager, _theme: &VoxyTheme) {}

/// Попап-предпросмотр фото и видео поверх текущего экрана (без блокировок контекста)
fn show_video_overlay_in_screen(ui: &mut Ui, dm: &mut DataManager, theme: &VoxyTheme) {
    let mut close_media = false;
    if let Some(preview) = dm.file_preview.as_mut() {
        match preview.kind {
            PreviewMediaKind::Video => {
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
            PreviewMediaKind::Image => {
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
            PreviewMediaKind::Text => {}
        }
    }

    if close_media {
        dm.file_preview = None;
    }
}

/// Попап «О группе» поверх текущего экрана (без перестроения сетки окон)
fn show_group_profile_overlay_in_screen(ui: &mut Ui, dm: &mut DataManager, theme: &VoxyTheme) {
    let Some(gid) = dm.group_profile_overlay_chat_id else {
        return;
    };
    let Some(chat) = dm.chats.iter().find(|c| c.id == gid).cloned() else {
        dm.group_profile_overlay_chat_id = None;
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
        dm.group_profile_overlay_chat_id = None;
    }
}

/// Попап звонка поверх чата с кнопкой «Свернуть звонок» для возврата в чат
fn show_call_popup_over_chat(ui: &mut Ui, dm: &mut DataManager, theme: &VoxyTheme) {
    if !dm.call.active || !dm.call.overlay_over_chat {
        return;
    }

    let now = ui.input(|i| i.time);
    let elapsed = (now - dm.call.started_at).max(0.0) as u64;
    let mins = elapsed / 60;
    let secs = elapsed % 60;
    let speaker_now = dm.current_speaker_name(now);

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
                    RichText::new(format!("Звонок: {}", dm.call.peer_name))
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
                for (idx, p) in dm.call.participants.iter().enumerate() {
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
        dm.call.overlay_over_chat = false;
    } else if hangup_call {
        dm.end_call();
    }
}

fn show_active_call_top_pill(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
) {
    if !dm.call.active {
        return;
    }

    let now = ui.input(|i| i.time);
    let elapsed = (now - dm.call.started_at).max(0.0) as u64;
    let mins = elapsed / 60;
    let secs = elapsed % 60;
    let speaker_now = dm.current_speaker_name(now);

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
                        RichText::new(format!("Звонок: {}", dm.call.peer_name))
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

fn show_chat_list_column(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    is_narrow: bool,
) {
    show_active_call_top_pill(ui, state, dm, theme);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Чаты")
                .size(21.0)
                .strong()
                .color(theme.text_highlight),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (s_rect, s_resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
            if s_resp.hovered() {
                ui.painter()
                    .rect_filled(s_rect, CornerRadius::same(6), theme.bg_hover);
            }
            paint_icon(
                ui.painter(),
                s_rect.shrink(5.0),
                VoxyIcon::Search,
                theme.text_primary,
            );
            if s_resp.clicked() {
                state.requested_search_context = Some(SearchContext::ChatList);
                let cr = ui.clip_rect();
                dm.popup_context_rect = Some([cr.min.x, cr.min.y, cr.max.x, cr.max.y]);
            }
        });
    });

    ui.add_space(8.0);
    show_filter_tabs(ui, state, theme);
    ui.add_space(8.0);

    let nav_bar_height = 66.0;
    let list_height = (ui.available_height() - nav_bar_height).max(100.0);

    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), list_height),
        Layout::top_down(Align::Min),
        |ui| {
            ScrollArea::vertical()
                .id_salt(("chats_sidebar_scroll", ui.id()))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut clicked_id = None;

                    let filtered: Vec<&ChatPreview> = dm
                        .chats
                        .iter()
                        .filter(|c| match state.active_filter {
                            ChatTab::All => true,
                            other => c.category == other,
                        })
                        .collect();

                    let pinned: Vec<&&ChatPreview> = filtered.iter().filter(|c| c.pinned).collect();
                    let regular: Vec<&&ChatPreview> =
                        filtered.iter().filter(|c| !c.pinned).collect();

                    for chat in &pinned {
                        if show_chat_row(ui, chat, state.selected_chat_id == Some(chat.id), theme)
                            .clicked()
                        {
                            clicked_id = Some(chat.id);
                        }
                    }

                    if !pinned.is_empty() && !regular.is_empty() {
                        ui.add_space(6.0);
                        let (sep_rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 1.0),
                            Sense::hover(),
                        );
                        ui.painter().rect_filled(sep_rect, 0.0, theme.border_subtle);
                        ui.add_space(6.0);
                    }

                    for chat in regular {
                        if show_chat_row(ui, chat, state.selected_chat_id == Some(chat.id), theme)
                            .clicked()
                        {
                            clicked_id = Some(chat.id);
                        }
                    }

                    if let Some(id) = clicked_id {
                        state.main_chats_selected_id = Some(id);
                        state.selected_chat_id = Some(id);
                        dm.selected_chat_id = Some(id);
                        dm.green_outline_chat_id = Some(id);
                        if is_narrow {
                            state.narrow_dialog_open = true;
                        }
                        if let Some(c) = dm.chats.iter_mut().find(|c| c.id == id) {
                            c.unread_count = 0;
                        }
                    }
                });
        },
    );

    ui.add_space(6.0);
    show_floating_bottom_nav(ui, state, theme);
}

fn show_servers_list_column(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    is_narrow: bool,
) {
    show_active_call_top_pill(ui, state, dm, theme);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Сервера")
                .size(21.0)
                .strong()
                .color(theme.text_highlight),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if dm.server_list_collapsed {
                if ui.add(VoxyButton::new("Список").ghost().small()).clicked() {
                    dm.server_list_collapsed = false;
                }
            }
            let (s_rect, s_resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
            if s_resp.hovered() {
                ui.painter()
                    .rect_filled(s_rect, CornerRadius::same(6), theme.bg_hover);
            }
            paint_icon(
                ui.painter(),
                s_rect.shrink(5.0),
                VoxyIcon::Search,
                theme.text_primary,
            );
            if s_resp.clicked() {
                state.requested_search_context = Some(SearchContext::Servers);
                let cr = ui.clip_rect();
                dm.popup_context_rect = Some([cr.min.x, cr.min.y, cr.max.x, cr.max.y]);
            }
        });
    });

    ui.add_space(8.0);
    let nav_bar_height = 66.0;
    let body_h = (ui.available_height() - nav_bar_height).max(100.0);

    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), body_h),
        Layout::top_down(Align::Min),
        |ui| {
            if !dm.server_list_collapsed {
                ScrollArea::vertical()
                    .id_salt(("servers_full_list_scroll", ui.id()))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut pick_srv: Option<(u64, u64)> = None;
                        for srv in &dm.servers {
                            let selected = dm.selected_server_id == Some(srv.id);
                            let (row_r, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 64.0),
                                Sense::click(),
                            );
                            if selected {
                                ui.painter().rect_filled(row_r, theme.radius, theme.bg_card);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(
                                    row_r,
                                    theme.radius,
                                    Palette::WHITE_ALPHA_03,
                                );
                            }

                            let av_c = Pos2::new(row_r.left() + 26.0, row_r.center().y);
                            ui.painter().circle_filled(av_c, 21.0, theme.bg_avatar);
                            ui.painter().text(
                                av_c,
                                Align2::CENTER_CENTER,
                                &srv.badge,
                                FontId::proportional(14.0),
                                theme.text_highlight,
                            );

                            ui.painter().text(
                                Pos2::new(row_r.left() + 58.0, row_r.top() + 14.0),
                                Align2::LEFT_TOP,
                                &srv.name,
                                FontId::proportional(14.5),
                                theme.text_highlight,
                            );
                            ui.painter().text(
                                Pos2::new(row_r.left() + 58.0, row_r.top() + 34.0),
                                Align2::LEFT_TOP,
                                format!(
                                    "{} участников • {} каналов",
                                    srv.members_online,
                                    srv.channels.len()
                                ),
                                FontId::proportional(12.0),
                                theme.text_muted,
                            );

                            if resp.clicked() {
                                let first_ch = srv
                                    .channels
                                    .iter()
                                    .find(|c| c.kind == ServerChannelKind::Text)
                                    .or_else(|| srv.channels.first())
                                    .map(|c| c.id)
                                    .unwrap_or(101);
                                pick_srv = Some((srv.id, first_ch));
                            }
                            ui.add_space(4.0);
                        }

                        if let Some((sid, cid)) = pick_srv {
                            dm.selected_server_id = Some(sid);
                            dm.selected_server_channel_id = Some(cid);
                            dm.server_list_collapsed = true;
                        }
                    });
            } else {
                let rail_w = 48.0;
                let ch_col_w = (ui.available_width() - rail_w - 8.0).max(120.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    Frame::new()
                        .fill(theme.bg_surface)
                        .stroke(Stroke::new(1.0, theme.border_subtle))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(4))
                        .show(ui, |ui| {
                            ui.set_width(rail_w - 8.0);
                            ui.set_height((body_h - 10.0).max(80.0));
                            ui.vertical_centered(|ui| {
                                for srv in &dm.servers {
                                    let active = dm.selected_server_id == Some(srv.id);
                                    let (c_r, c_resp) =
                                        ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                                    let bg = if active {
                                        theme.accent
                                    } else if c_resp.hovered() {
                                        theme.bg_hover
                                    } else {
                                        theme.bg_element
                                    };
                                    ui.painter().circle_filled(c_r.center(), 16.0, bg);
                                    if active {
                                        ui.painter().circle_stroke(
                                            c_r.center(),
                                            16.0,
                                            Stroke::new(1.5, theme.accent_light),
                                        );
                                    }
                                    ui.painter().text(
                                        c_r.center(),
                                        Align2::CENTER_CENTER,
                                        &srv.badge,
                                        FontId::proportional(11.5),
                                        theme.text_highlight,
                                    );
                                    if c_resp.clicked() {
                                        dm.selected_server_id = Some(srv.id);
                                        if let Some(first_ch) = srv
                                            .channels
                                            .iter()
                                            .find(|c| c.kind == ServerChannelKind::Text)
                                            .or_else(|| srv.channels.first())
                                        {
                                            dm.selected_server_channel_id = Some(first_ch.id);
                                        }
                                    }
                                    ui.add_space(6.0);
                                }
                            });
                        });

                    let srv_idx = dm
                        .selected_server_id
                        .and_then(|id| dm.servers.iter().position(|s| s.id == id))
                        .unwrap_or(0);
                    let srv_name = dm.servers[srv_idx].name.clone();
                    let channels = dm.servers[srv_idx].channels.clone();

                    ui.allocate_ui_with_layout(
                        Vec2::new(ch_col_w, body_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ScrollArea::vertical()
                                .id_salt(("server_collapsed_channels_scroll", srv_idx, ui.id()))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(&srv_name)
                                            .strong()
                                            .size(14.0)
                                            .color(theme.text_highlight),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("ЧАТЫ И ТЕКСТОВЫЕ КАНАЛЫ")
                                            .size(10.0)
                                            .strong()
                                            .color(theme.text_muted),
                                    );
                                    ui.add_space(4.0);

                                    for ch in channels
                                        .iter()
                                        .filter(|c| c.kind == ServerChannelKind::Text)
                                    {
                                        let active = dm.selected_server_channel_id == Some(ch.id);
                                        let (r, resp) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 34.0),
                                            Sense::click(),
                                        );
                                        if active {
                                            ui.painter().rect_filled(
                                                r,
                                                theme.radius,
                                                theme.bg_card,
                                            );
                                        } else if resp.hovered() {
                                            ui.painter().rect_filled(
                                                r,
                                                theme.radius,
                                                Palette::WHITE_ALPHA_03,
                                            );
                                        }
                                        ui.painter().text(
                                            Pos2::new(r.left() + 10.0, r.center().y),
                                            Align2::LEFT_CENTER,
                                            format!("#  {}", ch.name),
                                            FontId::proportional(13.0),
                                            if active {
                                                theme.text_highlight
                                            } else {
                                                theme.text_primary
                                            },
                                        );
                                        if resp.clicked() {
                                            dm.selected_server_channel_id = Some(ch.id);
                                            if is_narrow {
                                                state.narrow_dialog_open = true;
                                            }
                                        }
                                        ui.add_space(3.0);
                                    }

                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new("ГОЛОСОВЫЕ КАНАЛЫ")
                                            .size(10.0)
                                            .strong()
                                            .color(theme.text_muted),
                                    );
                                    ui.add_space(4.0);

                                    let now = ui.input(|i| i.time);
                                    let active_speaker = dm.current_speaker_name(now);

                                    for ch in channels
                                        .iter()
                                        .filter(|c| c.kind == ServerChannelKind::Voice)
                                    {
                                        let active_v = dm.call.active && dm.call.chat_id == ch.id;
                                        let (r, resp) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 34.0),
                                            Sense::click(),
                                        );
                                        if active_v {
                                            ui.painter().rect_filled(
                                                r,
                                                theme.radius,
                                                Palette::GREEN_ALPHA_15,
                                            );
                                        } else if resp.hovered() {
                                            ui.painter().rect_filled(
                                                r,
                                                theme.radius,
                                                Palette::WHITE_ALPHA_03,
                                            );
                                        }
                                        paint_icon(
                                            ui.painter(),
                                            Rect::from_center_size(
                                                Pos2::new(r.left() + 14.0, r.center().y),
                                                Vec2::splat(13.0),
                                            ),
                                            VoxyIcon::Speaker,
                                            if active_v {
                                                theme.status_online
                                            } else {
                                                theme.text_muted
                                            },
                                        );
                                        ui.painter().text(
                                            Pos2::new(r.left() + 28.0, r.center().y),
                                            Align2::LEFT_CENTER,
                                            &ch.name,
                                            FontId::proportional(13.0),
                                            theme.text_highlight,
                                        );
                                        if resp.clicked() {
                                            state.start_server_call = Some((
                                                ch.id,
                                                format!("{} • {}", srv_name, ch.name),
                                            ));
                                        }

                                        let mut users_to_show = ch.active_users.clone();
                                        if active_v {
                                            for p in &dm.call.participants {
                                                if !users_to_show.contains(p) {
                                                    users_to_show.push(p.clone());
                                                }
                                            }
                                        }
                                        let mut picked_voice_user: Option<(String, [f32; 2])> =
                                            None;
                                        let mut picked_voice_user: Option<(String, [f32; 2])> =
                                            None;
                                        for u in users_to_show {
                                            let is_spk = active_v
                                                && active_speaker.as_deref() == Some(u.as_str());
                                            let (row_r, u_resp) = ui.allocate_exact_size(
                                                Vec2::new(
                                                    (ui.available_width() - 18.0).max(80.0),
                                                    24.0,
                                                ),
                                                Sense::click(),
                                            );
                                            let draw_r = egui::Rect::from_min_size(
                                                egui::Pos2::new(row_r.left() + 18.0, row_r.top()),
                                                Vec2::new(
                                                    (row_r.width() - 18.0).max(60.0),
                                                    row_r.height(),
                                                ),
                                            );
                                            if u_resp.hovered() {
                                                ui.painter().rect_filled(
                                                    draw_r,
                                                    CornerRadius::same(7),
                                                    theme.bg_hover,
                                                );
                                                ui.painter().rect_stroke(
                                                    draw_r,
                                                    CornerRadius::same(7),
                                                    Stroke::new(1.0, theme.border_default),
                                                    StrokeKind::Inside,
                                                );
                                            }
                                            let av_c = egui::Pos2::new(
                                                draw_r.left() + 13.0,
                                                draw_r.center().y,
                                            );
                                            ui.painter().circle_filled(av_c, 9.0, theme.bg_avatar);
                                            if is_spk {
                                                ui.painter().circle_stroke(
                                                    av_c,
                                                    9.5,
                                                    Stroke::new(1.5, theme.status_online),
                                                );
                                            }
                                            let init: String = u.chars().take(2).collect();
                                            ui.painter().text(
                                                av_c,
                                                egui::Align2::CENTER_CENTER,
                                                init,
                                                egui::FontId::proportional(9.5),
                                                theme.text_highlight,
                                            );
                                            ui.painter().text(
                                                egui::Pos2::new(av_c.x + 15.0, draw_r.center().y),
                                                egui::Align2::LEFT_CENTER,
                                                u.clone(),
                                                egui::FontId::proportional(11.5),
                                                if u_resp.hovered() || is_spk {
                                                    theme.text_highlight
                                                } else {
                                                    theme.text_muted
                                                },
                                            );
                                            if u_resp.clicked() {
                                                let c = draw_r.center();
                                                picked_voice_user = Some((u.clone(), [c.x, c.y]));
                                            }
                                            ui.add_space(2.0);
                                        }
                                        if let Some((uname, pos)) = picked_voice_user {
                                            dm.inspect_user_at(&uname, Some(pos));
                                        }

                                        ui.add_space(4.0);
                                    }
                                });
                        },
                    );
                });
            }
        },
    );

    ui.add_space(6.0);
    show_floating_bottom_nav(ui, state, theme);
}

fn draw_chat_conversation_pane(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    is_narrow: bool,
    is_server_channel: bool,
    srv_idx: usize,
    ch_id: u64,
    ch_title: String,
    srv_name: String,
    chat_id: u64,
    title: String,
    is_online: bool,
    is_typing: bool,
    is_group: bool,
    members_count: usize,
) {
    let initials: String = title.chars().take(2).collect();
    let pane_total_h = ui.available_height().max(140.0);
    let frame_margin: f32 = 10.0;
    let usable_h = (pane_total_h - 2.0 * frame_margin).max(100.0);

    let header_h: f32 = 34.0;
    let sep_h: f32 = 8.0;
    let input_h: f32 = 34.0;
    let bottom_gap: f32 = 4.0;
    let content_h = (usable_h - header_h - sep_h - input_h - bottom_gap).max(40.0);

    let pane_full_rect = ui.max_rect();
    dm.active_dialog_rect = Some([
        pane_full_rect.min.x,
        pane_full_rect.min.y,
        pane_full_rect.max.x,
        pane_full_rect.max.y,
    ]);

    Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(frame_margin as i8))
        .show(ui, |ui| {
            let inner_w = ui.available_width();
            ui.set_width(inner_w);
            ui.set_min_height(usable_h);
            ui.set_max_height(usable_h);

            // 1. Header (exact header_h = 34.0)
            ui.allocate_ui_with_layout(
                Vec2::new(inner_w, header_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if is_server_channel {
                        if is_narrow {
                            if ui.add(VoxyButton::new("< Каналы").small()).clicked() {
                                state.narrow_dialog_open = false;
                            }
                        }
                        ui.label(
                            RichText::new(format!("# {ch_title}"))
                                .strong()
                                .size(15.0)
                                .color(theme.text_highlight),
                        );
                        ui.label(
                            RichText::new(format!("• {srv_name}"))
                                .size(12.0)
                                .color(theme.text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (sr_r, sr_resp) =
                                ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                            ui.painter().rect_filled(
                                sr_r,
                                CornerRadius::same(8),
                                if sr_resp.hovered() {
                                    theme.bg_hover
                                } else {
                                    theme.bg_element
                                },
                            );
                            paint_icon(
                                ui.painter(),
                                sr_r.shrink(6.0),
                                VoxyIcon::Search,
                                theme.text_primary,
                            );
                            if sr_resp.clicked() {
                                state.requested_search_context = Some(SearchContext::Servers);
                                let cr = ui.clip_rect();
                                dm.popup_context_rect =
                                    Some([cr.min.x, cr.min.y, cr.max.x, cr.max.y]);
                            }
                        });
                    } else {
                        if is_narrow {
                            if ui.add(VoxyButton::new("< Чаты").small()).clicked() {
                                state.narrow_dialog_open = false;
                            }
                        }
                        voxy_presence_avatar(
                            ui,
                            &initials,
                            32.0,
                            if is_online {
                                PresenceStatus::Online
                            } else {
                                PresenceStatus::Offline
                            },
                        );

                        let header_info_resp = ui
                            .vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(
                                    RichText::new(&title)
                                        .strong()
                                        .size(14.0)
                                        .color(theme.text_highlight),
                                );
                                if is_typing {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.label(
                                            RichText::new("печатает")
                                                .size(11.0)
                                                .color(theme.accent_muted),
                                        );
                                        paint_typing_dots(ui, theme.accent_muted);
                                    });
                                } else if is_group {
                                    ui.label(
                                        RichText::new(format!(
                                            "{members_count} участников • профиль группы"
                                        ))
                                        .size(11.0)
                                        .color(theme.text_muted),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(if is_online {
                                            "в сети"
                                        } else {
                                            "был(а) недавно"
                                        })
                                        .size(11.0)
                                        .color(
                                            if is_online {
                                                Color32::from_rgb(0x6b, 0x9e, 0x82)
                                            } else {
                                                theme.text_muted
                                            },
                                        ),
                                    );
                                }
                            })
                            .response
                            .interact(Sense::click());

                        if is_group && header_info_resp.clicked() {
                            dm.group_profile_overlay_chat_id = Some(chat_id);
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (call_r, call_resp) =
                                ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                            let call_bg = if dm.call.active && dm.call.chat_id == chat_id {
                                theme.accent
                            } else if call_resp.hovered() {
                                theme.bg_hover
                            } else {
                                theme.bg_element
                            };
                            ui.painter()
                                .rect_filled(call_r, CornerRadius::same(8), call_bg);
                            paint_icon(
                                ui.painter(),
                                call_r.shrink(6.0),
                                VoxyIcon::Phone,
                                theme.text_highlight,
                            );
                            if call_resp.clicked() {
                                state.start_call_for_chat = Some((chat_id, title.clone()));
                            }

                            let (sr_r, sr_resp) =
                                ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                            ui.painter().rect_filled(
                                sr_r,
                                CornerRadius::same(8),
                                if sr_resp.hovered() {
                                    theme.bg_hover
                                } else {
                                    theme.bg_element
                                },
                            );
                            paint_icon(
                                ui.painter(),
                                sr_r.shrink(6.0),
                                VoxyIcon::Search,
                                theme.text_primary,
                            );
                            if sr_resp.clicked() {
                                state.requested_search_context =
                                    Some(SearchContext::SingleChat(chat_id));
                                let cr = ui.clip_rect();
                                dm.popup_context_rect =
                                    Some([cr.min.x, cr.min.y, cr.max.x, cr.max.y]);
                            }
                        });
                    }
                },
            );

            // 2. Separator (exact sep_h = 8.0)
            ui.allocate_ui_with_layout(
                Vec2::new(inner_w, sep_h),
                Layout::top_down(Align::Center),
                |ui| {
                    ui.separator();
                },
            );

            let ctx_num_id = if is_server_channel { ch_id } else { chat_id };
            let picker_key = if is_server_channel {
                ch_id.wrapping_add(1_000_000_000)
            } else {
                chat_id
            };
            let is_picker_here = state.attach_menu_chat_id == Some(picker_key);
            let has_staged_here = if is_server_channel {
                dm.channel_staged_files
                    .get(&ch_id)
                    .map(|v| !v.is_empty())
                    .unwrap_or(false)
            } else {
                dm.chat_staged_files
                    .get(&chat_id)
                    .map(|v| !v.is_empty())
                    .unwrap_or(false)
            };

            let staged_box_h: f32 = 28.0;
            let staged_gap_h: f32 = 4.0;
            let staged_total_h = if has_staged_here {
                staged_box_h + staged_gap_h
            } else {
                0.0
            };

            let picker_box_h: f32 = 96.0;
            let picker_gap_h: f32 = 4.0;
            let picker_total_h = if is_picker_here {
                picker_box_h + picker_gap_h
            } else {
                0.0
            };

            // Exact subtraction from content_h so (scroll_h + staged_total_h + picker_total_h) == content_h
            let scroll_h = (content_h - staged_total_h - picker_total_h).max(20.0);

            let mut submitted_text: Option<String> = None;

            // 3. Messages scroll area (exact scroll_h)
            ui.allocate_ui_with_layout(
                Vec2::new(inner_w, scroll_h),
                Layout::top_down(Align::Min),
                |ui| {
                    let conv = if is_server_channel {
                        ConvKey::Channel {
                            server_idx: srv_idx,
                            channel_id: ch_id,
                        }
                    } else {
                        ConvKey::Chat(chat_id)
                    };
                    draw_message_feed(ui, state, dm, theme, conv, ctx_num_id, is_server_channel);
                },
            );

            // 4. Staged files strip (exact staged_gap_h + staged_box_h = 32.0 when active)
            if has_staged_here {
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, staged_gap_h),
                    Layout::top_down(Align::Min),
                    |_| {},
                );
                let staged_snapshot: Vec<(String, String)> = if is_server_channel {
                    dm.channel_staged_files
                        .get(&ch_id)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    dm.chat_staged_files
                        .get(&chat_id)
                        .cloned()
                        .unwrap_or_default()
                };
                let mut remove_idx: Option<usize> = None;
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, staged_box_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        egui::ScrollArea::horizontal()
                            .id_salt((
                                "unified_staged_hscroll",
                                ui.id(),
                                ctx_num_id,
                                is_server_channel,
                            ))
                            .max_height(staged_box_h)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    for (idx, (fname, fsize)) in staged_snapshot.iter().enumerate()
                                    {
                                        Frame::new()
                                            .fill(theme.bg_element)
                                            .stroke(Stroke::new(1.0, theme.border_subtle))
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(8, 2))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(format!("{fname} ({fsize})"))
                                                            .size(11.0)
                                                            .color(theme.text_primary),
                                                    );
                                                    if ui
                                                        .add(
                                                            egui::Button::new("×")
                                                                .small()
                                                                .frame(false),
                                                        )
                                                        .clicked()
                                                    {
                                                        remove_idx = Some(idx);
                                                    }
                                                });
                                            });
                                    }
                                });
                            });
                    },
                );
                if let Some(idx) = remove_idx {
                    if is_server_channel {
                        if let Some(v) = dm.channel_staged_files.get_mut(&ch_id) {
                            if idx < v.len() {
                                v.remove(idx);
                            }
                        }
                    } else if let Some(v) = dm.chat_staged_files.get_mut(&chat_id) {
                        if idx < v.len() {
                            v.remove(idx);
                        }
                    }
                }
            }

            // 5. File picker box (exact picker_gap_h + picker_box_h = 100.0 when active)
            if is_picker_here {
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, picker_gap_h),
                    Layout::top_down(Align::Min),
                    |_| {},
                );
                let mut picked_file: Option<(String, String)> = None;
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, picker_box_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        Frame::new()
                            .fill(theme.bg_card)
                            .stroke(Stroke::new(1.0, theme.border_default))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width((inner_w - 16.0).max(120.0));
                                ui.set_max_height((picker_box_h - 16.0).max(40.0));
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Выбрать файл для отправки")
                                            .strong()
                                            .size(12.0)
                                            .color(theme.text_highlight),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .add(VoxyButton::new("Закрыть").ghost().small())
                                            .clicked()
                                        {
                                            state.attach_menu_chat_id = None;
                                            state.attach_menu_open = false;
                                        }
                                    });
                                });
                                ui.add_space(3.0);
                                egui::ScrollArea::vertical()
                                    .id_salt(("unified_picker_scroll", ui.id(), picker_key))
                                    .max_height(48.0)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                                            for up in &dm.upload_queue {
                                                if !matches!(up.state, TransferState::Failed) {
                                                    let lbl =
                                                        format!("{} • {}", up.name, up.size_label);
                                                    if ui
                                                        .add(VoxyButton::new(lbl).small())
                                                        .clicked()
                                                    {
                                                        picked_file = Some((
                                                            up.name.clone(),
                                                            up.size_label.clone(),
                                                        ));
                                                    }
                                                }
                                            }
                                            for m in &dm.media_gallery {
                                                if !m.failed {
                                                    let lbl =
                                                        format!("{} • {}", m.name, m.size_label);
                                                    if ui
                                                        .add(VoxyButton::new(lbl).small())
                                                        .clicked()
                                                    {
                                                        picked_file = Some((
                                                            m.name.clone(),
                                                            m.size_label.clone(),
                                                        ));
                                                    }
                                                }
                                            }
                                        });
                                    });
                            });
                    },
                );
                if let Some(file_pair) = picked_file {
                    if is_server_channel {
                        dm.channel_staged_files
                            .entry(ch_id)
                            .or_default()
                            .push(file_pair);
                    } else {
                        dm.chat_staged_files
                            .entry(chat_id)
                            .or_default()
                            .push(file_pair);
                    }
                    state.attach_menu_chat_id = None;
                    state.attach_menu_open = false;
                }
            }

            // 6. Fixed bottom_gap (4.0) + input_h (34.0) — invariant bottom Y coordinate
            ui.allocate_ui_with_layout(
                Vec2::new(inner_w, bottom_gap),
                Layout::top_down(Align::Min),
                |_| {},
            );

            let has_files_now = if is_server_channel {
                dm.channel_staged_files
                    .get(&ch_id)
                    .map(|v| !v.is_empty())
                    .unwrap_or(false)
            } else {
                dm.chat_staged_files
                    .get(&chat_id)
                    .map(|v| !v.is_empty())
                    .unwrap_or(false)
            };

            ui.allocate_ui_with_layout(
                Vec2::new(inner_w, input_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let plus_btn = if is_picker_here {
                        VoxyButton::new("+").primary().icon()
                    } else {
                        VoxyButton::new("+").icon()
                    };
                    if ui.add(plus_btn).clicked() {
                        if is_picker_here {
                            state.attach_menu_chat_id = None;
                            state.attach_menu_open = false;
                        } else {
                            state.attach_menu_chat_id = Some(picker_key);
                            state.attach_menu_open = true;
                        }
                    }

                    ui.spacing_mut().item_spacing.x = 6.0;
                    let send_btn_w = 86.0;
                    let input_w = (ui.available_width() - send_btn_w - 10.0).max(40.0);

                    let placeholder = if is_server_channel {
                        format!("Написать в #{ch_title}...")
                    } else {
                        "Сообщение или @user для упоминания...".to_string()
                    };

                    let draft_ref = if is_server_channel {
                        let key = format!("channel_{ch_id}");
                        &mut dm.pane_context_mut(&key).draft
                    } else {
                        dm.chat_drafts.entry(chat_id).or_default()
                    };

                    let resp = VoxyTextInput::new(draft_ref)
                        .id_salt(("unified_chat_input", ui.id(), ctx_num_id, is_server_channel))
                        .placeholder(&placeholder)
                        .width(input_w)
                        .show(ui);

                    let enter_pressed =
                        resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let can_send = !draft_ref.trim().is_empty() || has_files_now;

                    if (ui
                        .add(VoxyButton::new("Отправить").primary().enabled(can_send))
                        .clicked()
                        || enter_pressed)
                        && can_send
                    {
                        let text = if draft_ref.trim().is_empty() {
                            "Вложение".to_string()
                        } else {
                            draft_ref.trim().to_string()
                        };
                        draft_ref.clear();
                        submitted_text = Some(text);
                    }
                },
            );

            if let Some(text) = submitted_text {
                let files = if is_server_channel {
                    dm.channel_staged_files
                        .get_mut(&ch_id)
                        .map(std::mem::take)
                        .unwrap_or_default()
                } else {
                    dm.chat_staged_files
                        .get_mut(&chat_id)
                        .map(std::mem::take)
                        .unwrap_or_default()
                };

                let conv = if is_server_channel {
                    ConvKey::Channel {
                        server_idx: srv_idx,
                        channel_id: ch_id,
                    }
                } else {
                    ConvKey::Chat(chat_id)
                };
                if !is_server_channel {
                    dm.push_mention_notifications(chat_id, &dm.profile.full_name.clone(), &text);
                }

                // Сообщение уходит через менеджер: он назначает id и кладёт его в окно тех
                // панелей, которые сейчас внизу этой ленты.
                if files.is_empty() {
                    dm.push_message(conv, |id| own_message(id, text.clone(), None));
                } else {
                    for (i, (fname, fsize)) in files.into_iter().enumerate() {
                        let body = if i == 0 { text.clone() } else { fname.clone() };
                        let attachment = MessageAttachment::File {
                            name: fname,
                            size_label: fsize,
                        };
                        dm.push_message(conv, |id| own_message(id, body, Some(attachment)));
                    }
                }

                if !is_server_channel {
                    if let Some(chat) = dm.chats.iter_mut().find(|c| c.id == chat_id) {
                        if !chat.is_typing {
                            chat.preview_text = text;
                        }
                        chat.timestamp = "Сейчас".into();
                    }
                }
            }
        });
}
fn show_server_channel_dialog_column(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    is_narrow: bool,
) {
    let Some(srv_idx) = dm.selected_server_index() else {
        Frame::new()
            .fill(theme.bg_surface)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("Выберите сервер или перетащите вкладку/окно")
                            .size(14.0)
                            .color(theme.text_muted),
                    );
                });
            });
        let _ = is_narrow;
        return;
    };

    let srv_name = dm.servers[srv_idx].name.clone();
    let active_ch = dm.servers[srv_idx]
        .channels
        .iter()
        .find(|c| Some(c.id) == dm.selected_server_channel_id)
        .cloned()
        .or_else(|| dm.servers[srv_idx].channels.first().cloned());

    let Some(ch) = active_ch else {
        Frame::new()
            .fill(theme.bg_surface)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("В этом сервере нет каналов.")
                            .size(14.0)
                            .color(theme.text_muted),
                    );
                });
            });
        return;
    };

    let ch_id = ch.id;
    let ch_title = ch.name.clone();

    draw_chat_conversation_pane(
        ui,
        state,
        dm,
        theme,
        is_narrow,
        true,
        srv_idx,
        ch_id,
        ch_title,
        srv_name,
        0,
        String::new(),
        false,
        false,
        false,
        0,
    );
}

fn show_active_dialog_column(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    is_narrow: bool,
) {
    let _pane_r = ui.max_rect();
    let _cid = state.selected_chat_id.unwrap_or(0);
    let _surf_key = format!("dialog_col_{_cid}_{}", ui.id().value());
    dm.register_embedded_surface(&_surf_key, _pane_r, None);
    let Some(chat_id) = state.selected_chat_id else {
        Frame::new()
            .fill(theme.bg_surface)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("Выберите чат или перетащите вкладку/окно")
                            .size(14.0)
                            .color(theme.text_muted),
                    );
                });
            });
        let _ = is_narrow;
        return;
    };

    let active_chat_info = dm.chats.iter().find(|c| c.id == chat_id).cloned();
    let title = active_chat_info
        .as_ref()
        .map(|c| c.title.clone())
        .unwrap_or_else(|| "Диалог".into());
    let is_online = active_chat_info.as_ref().map(|c| c.online).unwrap_or(false);
    let is_typing = active_chat_info
        .as_ref()
        .map(|c| c.is_typing)
        .unwrap_or(false);
    let is_group = active_chat_info
        .as_ref()
        .map(|c| c.is_group)
        .unwrap_or(false);
    let members_count = active_chat_info
        .as_ref()
        .map(|c| c.members.len())
        .unwrap_or(0);

    draw_chat_conversation_pane(
        ui,
        state,
        dm,
        theme,
        is_narrow,
        false,
        0,
        0,
        String::new(),
        String::new(),
        chat_id,
        title,
        is_online,
        is_typing,
        is_group,
        members_count,
    );
}

fn draw_reaction_pill(
    ui: &mut Ui,
    kind: ReactionKind,
    count: u32,
    mine: bool,
    is_own: bool,
    theme: &VoxyTheme,
) -> egui::Response {
    let accent_c = kind.accent(theme);
    let bg = if mine {
        accent_c.linear_multiply(0.22)
    } else if is_own {
        theme.bg_element
    } else {
        theme.bg_card
    };
    let stroke_col = if mine { accent_c } else { theme.border_subtle };
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, stroke_col))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                paint_icon(
                    ui.painter(),
                    ir,
                    kind.icon(),
                    if mine { accent_c } else { theme.text_primary },
                );
                ui.label(RichText::new(format!("{count}")).size(11.0).color(if mine {
                    theme.text_highlight
                } else {
                    theme.text_primary
                }));
            });
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn apply_reaction_toggle(reactions: &mut Vec<(ReactionKind, u32, bool)>, kind: ReactionKind) {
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

fn render_rich_message_text(ui: &mut Ui, dm: &mut DataManager, text: &str, theme: &VoxyTheme) {
    let my_handle = dm
        .profile
        .username
        .trim()
        .trim_start_matches('@')
        .to_lowercase();
    let mut clicked_handle: Option<(String, [f32; 2])> = None;
    let has_mention = text
        .split_whitespace()
        .any(|w| w.starts_with('@') && w.len() > 1);

    if !has_mention {
        ui.label(RichText::new(text).size(13.0).color(theme.text_primary));
        return;
    }

    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for word in text.split_whitespace() {
                if word.starts_with('@') && word.len() > 1 {
                    let clean = word
                        .trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '@')
                        .to_string();
                    let clean_low = clean.trim_start_matches('@').to_lowercase();
                    let is_me_alias = clean_low == "me" || clean_low == my_handle;
                    let target_lookup = if clean_low == "me" {
                        dm.profile.username.clone()
                    } else {
                        clean.clone()
                    };

                    let lbl = egui::Label::new(RichText::new(word).strong().size(13.0).color(
                        if is_me_alias {
                            theme.status_online
                        } else {
                            theme.accent_light
                        },
                    ));
                    let resp = ui.add(lbl.sense(Sense::click()));
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        let r = resp.rect.expand2(Vec2::new(2.0, 0.0));
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(4),
                            theme.accent.linear_multiply(0.18),
                        );
                    }
                    if resp.clicked() {
                        let p = resp.rect.center();
                        clicked_handle = Some((target_lookup, [p.x, p.y]));
                    }
                } else {
                    ui.label(RichText::new(word).size(13.0).color(theme.text_primary));
                }
            }
        });
    });

    if let Some((handle, pos)) = clicked_handle {
        dm.inspect_user_at(&handle, Some(pos));
    }
}
fn own_message(
    id: MessageId,
    text: String,
    attachment: Option<MessageAttachment>,
) -> ChatMessageItem {
    ChatMessageItem {
        id,
        author: "Вы".into(),
        is_own: true,
        text,
        timestamp: "Сейчас".into(),
        attachment,
        reactions: vec![],
    }
}

/// Запас (px) вокруг видимой области, в котором сообщения ещё рисуются: так они уже
/// разложены, когда въезжают в кадр, и не "выпрыгивают" при быстрой прокрутке.
const FEED_CULL_MARGIN: f32 = 240.0;

/// Невидимый проход: измеряет сообщения окон, у которых ещё нет высоты, с той же шириной
/// переноса строк, что и при настоящей отрисовке, и пересчитывает спейсеры.
fn measure_unseen_messages(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    key: ViewKey,
    frame: &mut ViewFrame,
) {
    if frame.messages().all(|m| dm.is_height_known(key, m.id)) {
        return;
    }
    let width = if frame.content_width > 0.0 {
        frame.content_width
    } else {
        (ui.available_width() - 12.0).max(1.0)
    };
    let rect = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(width, 100_000.0));
    let viewport = ui.clip_rect().expand2(Vec2::new(0.0, FEED_CULL_MARGIN));
    let mut probe = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("message_measure_pass")
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min))
            .invisible(),
    );
    let mut measured: Vec<(MessageId, f32)> = Vec::new();
    for msg in frame.messages() {
        if dm.is_height_known(key, msg.id) {
            continue;
        }
        let top = probe.cursor().min.y;
        draw_message_bubble(&mut probe, state, dm, msg, theme);
        probe.add_space(6.0);
        measured.push((msg.id, probe.cursor().min.y - top));
    }
    dm.record_heights(key, &measured);
    dm.refresh_message_view(key, frame);
}

/// Лента сообщений на оконной модели. Окна (pre, current, post) загружаются заранее, но
/// рисуется только то, что уже показано пользователю: длина ленты и полосы прокрутки равна
/// высоте показанного, а подготовленные окна подключаются, когда пользователь подходит к
/// границе. Показанное остаётся в длине и после выгрузки окон (спейсеры по измеренным высотам).
/// Логика окон — в `DataManager::{begin,end}_message_view` (см. `voxy_ui::messages`).
fn draw_message_feed(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    conv: ConvKey,
    ctx_num_id: u64,
    is_server_channel: bool,
) {
    let key: ViewKey = (conv, ctx_num_id);
    let pass = ui.ctx().cumulative_pass_nr();
    let now = ui.input(|i| i.time);
    let mut frame = dm.begin_message_view(key, pass, now, ui.available_width());
    // Ещё не виденные сообщения измеряем до отрисовки: так спейсеры и компенсация прокрутки
    // точны, и лента не прыгает, когда в окна входит новая часть истории.
    measure_unseen_messages(ui, state, dm, theme, key, &mut frame);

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

    let mut positions = std::mem::take(&mut frame.positions);
    let mut toggle: Option<(MessageId, ReactionKind)> = None;
    let mut content_w = 0.0;
    // Видимая область в координатах родителя (до входа в ScrollArea — внутри clip_rect
    // уже контентный, а не вьюпорт). Расширяем на FEED_CULL_MARGIN, чтобы сообщения
    // у границы уже были разложены, когда въезжают в кадр.
    let viewport = ui
        .clip_rect()
        .intersect(ui.max_rect())
        .expand2(Vec2::new(0.0, FEED_CULL_MARGIN));
    let output = area.show(ui, |ui| {
        // Координаты сообщений считаем от верха контента — они не зависят от прокрутки.
        let origin = ui.cursor().min.y;
        let width = ui.available_width();
        content_w = width;

        if frame.above_px > 0.0 {
            ui.allocate_space(Vec2::new(width, frame.above_px));
        }
        if frame.is_empty {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Нет сообщений в этом чате.").color(theme.text_muted));
            });
        }
        // Виртуализация: сообщения вне экрана (с запасом) не раскладываем, а резервируем место
        // по измеренной высоте — размеры и позиции остаются теми же, но CPU не тратится на
        // вёрстку и формы невидимых пузырей. Неизмеренные сообщения рисуются всегда.
        let item_spacing = ui.spacing().item_spacing.y;
        for msg in frame.messages() {
            let top_screen = ui.cursor().min.y;
            let top = top_screen - origin;
            let offscreen_height = dm
                .known_height(key, msg.id)
                .filter(|h| top_screen + h < viewport.min.y || top_screen > viewport.max.y);
            if let Some(h) = offscreen_height {
                ui.allocate_space(Vec2::new(width, h));
                positions.push((msg.id, top, top + h));
                continue;
            }
            if let Some(reaction) = draw_message_bubble(ui, state, dm, msg, theme) {
                toggle = Some((msg.id, reaction));
            }
            ui.add_space(6.0);
            positions.push((msg.id, top, ui.cursor().min.y - origin));
        }
        if frame.below_px > 0.0 {
            ui.allocate_space(Vec2::new(width, frame.below_px));
        }
    });

    // Скролл прячет попап реакций — детектим по фактическому изменению offset ленты.
    // Работает для любого источника скролла: колесо мыши, трекпад, тач-drag (в wasm тоже), программный скролл.
    // smooth_scroll_delta на таче часто нулевой (скролл идёт через touch-drag внутри ScrollArea), поэтому только offset.
    let feed_moved = (output.state.offset.y - state.last_feed_offset_y).abs() > 0.5;
    state.last_feed_offset_y = output.state.offset.y;
    if feed_moved {
        state.reactions_open_msg_id = None;
        state.reactions_popup_pos = None;
    }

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
    // Реакция меняет главную копию и только то окно, где лежит сообщение.
    if let Some((id, kind)) = toggle {
        dm.update_message(conv, id, |m| apply_reaction_toggle(&mut m.reactions, kind));
    }
    if needs_frame {
        // Компенсация прокрутки применяется на следующем кадре.
        ui.ctx().request_repaint();
    }
    if dm.history_pending() {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}

/// Собирает pointer-состояние из ui.input() один раз за кадр и инкапсулирует все проверки
/// хитбокса пузыря (ПКМ/ЛКМ/тап/мимо). Чтобы не размазывать ui.input() по всему телу функции.
struct BubblePointerInput {
    primary_clicked: bool,
    secondary_clicked: bool,
    any_click: bool,
    pointer_in_bubble: bool,
    is_touch: bool,
    pointer_pos: Option<Pos2>,
}

impl BubblePointerInput {
    fn new(ui: &mut Ui, bubble_rect: Rect) -> Self {
        let (primary_clicked, secondary_clicked, any_click, pointer_pos, is_touch) =
            ui.input(|i| {
                (
                    i.pointer.primary_clicked(),
                    i.pointer.secondary_clicked(),
                    i.pointer.any_click(),
                    i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()),
                    i.any_touches(),
                )
            });
        let pointer_in_bubble = pointer_pos
            .map(|p| bubble_rect.contains(p))
            .unwrap_or(false);
        Self {
            primary_clicked,
            secondary_clicked,
            any_click,
            pointer_in_bubble,
            is_touch,
            pointer_pos,
        }
    }

    /// ПКМ мышью по пузырю (десктоп) — toggle попапа.
    #[inline(always)]
    const fn desktop_right_click_on_bubble(&self) -> bool {
        self.secondary_clicked && self.pointer_in_bubble
    }

    /// Тап по пузырю на таче (ЛКМ + тач + в пузыре).
    #[inline(always)]
    const fn touch_tap_on_bubble(&self) -> bool {
        self.is_touch && self.primary_clicked && self.pointer_in_bubble
    }

    /// ЛКМ мышью где угодно (десктоп; не тач) — закрыть попап.
    #[inline(always)]
    const fn desktop_left_click_anywhere(&self) -> bool {
        !self.is_touch && self.primary_clicked
    }

    /// Тач-тап мимо пузыря — закрыть попап.
    #[inline(always)]
    const fn touch_tap_outside_bubble(&self) -> bool {
        self.is_touch && self.any_click && !self.pointer_in_bubble
    }

    /// Клик мимо пузыря (любой) — для закрытия попапа.
    #[inline(always)]
    const fn click_outside_bubble(&self) -> bool {
        self.any_click && !self.pointer_in_bubble
    }

    #[inline(always)]
    const fn pointer_pos(&self) -> Option<Pos2> {
        self.pointer_pos
    }
}

fn draw_message_bubble(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    msg: &ChatMessageItem,
    theme: &VoxyTheme,
) -> Option<ReactionKind> {
    let mut toggled_kind = None;
    let max_bubble_w = (ui.available_width() * 0.72).clamp(200.0, 480.0);
    let align = if msg.is_own { Align::Max } else { Align::Min };
    let is_mobile = cfg!(any(target_os = "android", target_os = "ios"));

    let fill = if msg.is_own {
        Color32::from_rgb(0x1e, 0x33, 0x28)
    } else {
        theme.bg_card
    };
    let stroke = if msg.is_own {
        Stroke::new(1.0, Color32::from_rgb(0x1e, 0x33, 0x28))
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

    let mut inline_pill_hit = false;
    let mut open_file_pair: Option<(String, String)> = None;

    // Вся вёрстка пузыря — в child UI с нужным align. В конце добавляем interact(Sense::click())
    // на фактический rect содержимого, чтобы ПКМ ловился по ВСЕМУ пузырю.
    let bubble_interact_resp = ui.with_layout(Layout::top_down(align), |ui| {
        let frame_inner = Frame::new()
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

                render_rich_message_text(ui, dm, &msg.text, theme);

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
                        if draw_reaction_pill(ui, kind, count, mine, msg.is_own, theme).clicked() {
                            toggled_kind = Some(kind);
                            inline_pill_hit = true;
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(if msg.is_own {
                                format!("{}  ✓✓", msg.timestamp)
                            } else {
                                msg.timestamp.clone()
                            })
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

        // Возвращаем rect фрейма + флаг «тап попал по встроенной плашке реакции».
        (frame_inner.response.rect, inline_pill_hit)
    });

    // Хитбокс пузыря — rect фрейма.
    let (bubble_rect, inline_pill_hit) = bubble_interact_resp.inner;
    let inp = BubblePointerInput::new(ui, bubble_rect);
    let was_open = state.reactions_open_msg_id == Some(msg.id);

    // Попап (если открыт) рендерим ДО обработки кликов пузыря.
    if was_open {
        let popup_pos = state
            .reactions_popup_pos
            .unwrap_or_else(|| bubble_rect.center_top());
        egui::Area::new(ui.next_auto_id().with("reactions_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(popup_pos)
            .show(ui.ctx(), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                egui::ScrollArea::both()
                    .max_width(200.0)
                    .max_height(180.0)
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .fill(theme.bg_card)
                            .stroke(egui::Stroke::new(1.0, theme.border_subtle))
                            .corner_radius(egui::CornerRadius::same(0))
                            .inner_margin(egui::Margin::symmetric(6, 4))
                            .show(ui, |ui| {
                                for kind in ReactionKind::ALL {
                                    let already_set = msg
                                        .reactions
                                        .iter()
                                        .any(|(k, _, mine)| k == &kind && *mine);
                                    let (r_rect, r_resp) = ui
                                        .allocate_exact_size(Vec2::new(36.0, 24.0), Sense::click());
                                    if r_resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        ui.painter().rect_filled(
                                            r_rect,
                                            CornerRadius::same(0),
                                            theme.bg_hover,
                                        );
                                    }
                                    if already_set {
                                        ui.painter().rect_filled(
                                            r_rect.shrink(2.0),
                                            CornerRadius::same(0),
                                            kind.accent(theme).linear_multiply(0.3),
                                        );
                                    }
                                    ui.painter().text(
                                        r_rect.center(),
                                        Align2::CENTER_CENTER,
                                        kind.emoji(),
                                        FontId::proportional(16.0),
                                        Color32::WHITE,
                                    );
                                    if r_resp.clicked() {
                                        toggled_kind = Some(kind);
                                        state.reactions_open_msg_id = None;
                                        state.reactions_popup_pos = None;
                                    }
                                }
                            });
                    });
            });
    }

    // Клик мимо попапа — закрыть (только если попап был открыт в начале кадра).
    if inp.click_outside_bubble() && was_open {
        state.reactions_open_msg_id = None;
        state.reactions_popup_pos = None;
    }

    match inp {
        inp if inp.desktop_right_click_on_bubble() => {
            state.reactions_open_msg_id = if state.reactions_open_msg_id == Some(msg.id) {
                None
            } else {
                Some(msg.id)
            };
            state.reactions_popup_pos = if state.reactions_open_msg_id.is_some() {
                inp.pointer_pos()
            } else {
                None
            };
        }
        // Тап по пузырю на таче (открыть, если был закрыт). Не срабатывает, если тап попал по встроенной плашке реакции — та сама обрабатывает клик (toggle).
        inp if inp.touch_tap_on_bubble() && !was_open && !inline_pill_hit => {
            state.reactions_open_msg_id = Some(msg.id);
            state.reactions_popup_pos = inp.pointer_pos();
        }
        // Тап по пузырю на таче, когда попап уже открыт — закрыть (но не если тап по плашке реакции).
        inp if inp.touch_tap_on_bubble() && was_open && !inline_pill_hit => {
            state.reactions_open_msg_id = None;
            state.reactions_popup_pos = None;
        }
        // ЛКМ мышью где угодно + тач-тап мимо пузыря — закрыть.
        inp if (inp.desktop_left_click_anywhere() || inp.touch_tap_outside_bubble())
            && state.reactions_open_msg_id == Some(msg.id) =>
        {
            state.reactions_open_msg_id = None;
            state.reactions_popup_pos = None;
        }
        _ => {}
    }

    if let Some((fname, fsize)) = open_file_pair {
        let _pr = dm.active_dialog_rect.unwrap_or_else(|| {
            let _mr = ui.clip_rect();
            [_mr.min.x, _mr.min.y, _mr.max.x, _mr.max.y]
        });
        dm.open_file_preview(&fname, &fsize);
        if let Some(_p) = dm.file_preview.as_mut() {
            _p.context_rect = Some(_pr);
        }
    }

    toggled_kind
}

fn show_filter_tabs(ui: &mut Ui, state: &mut ChatsScreenState, theme: &VoxyTheme) {
    let tabs = [
        (ChatTab::All, "Все", 4),
        (ChatTab::Personal, "Личные", 2),
        (ChatTab::Work, "Работа", 2),
    ];

    Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            let total_w = ui.available_width();
            let tab_w = (total_w - 8.0) / 3.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (tab, label, count) in tabs {
                    let active = state.active_filter == tab;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(tab_w, 30.0), Sense::click());

                    if resp.clicked() {
                        state.active_filter = tab;
                    }

                    if ui.is_rect_visible(rect) {
                        let painter = ui.painter();
                        if active {
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(10),
                                Palette::GREEN_ALPHA_15,
                            );
                            painter.rect_stroke(
                                rect,
                                CornerRadius::same(10),
                                Stroke::new(1.0, Palette::GREEN_ALPHA_35),
                                StrokeKind::Inside,
                            );
                        } else if resp.hovered() {
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(10),
                                Palette::WHITE_ALPHA_03,
                            );
                        }

                        let text_color = if active {
                            theme.text_highlight
                        } else {
                            theme.text_muted
                        };

                        let badge_w = 18.0;
                        let badge_h = 16.0;
                        let gap = 6.0;

                        let galley = painter.layout_no_wrap(
                            label.to_string(),
                            FontId::proportional(13.0),
                            text_color,
                        );
                        let content_w = galley.size().x + gap + badge_w;
                        let start_x = rect.center().x - content_w * 0.5;

                        painter.galley(
                            Pos2::new(start_x, rect.center().y - galley.size().y * 0.5),
                            galley,
                            text_color,
                        );

                        let badge_rect = Rect::from_min_size(
                            Pos2::new(
                                start_x + content_w - badge_w,
                                rect.center().y - badge_h * 0.5,
                            ),
                            Vec2::new(badge_w, badge_h),
                        );
                        let badge_bg = if active {
                            theme.accent
                        } else {
                            theme.bg_element
                        };
                        let badge_fg = if active {
                            theme.text_highlight
                        } else {
                            theme.text_muted
                        };

                        painter.rect_filled(badge_rect, CornerRadius::same(8), badge_bg);
                        painter.text(
                            badge_rect.center(),
                            Align2::CENTER_CENTER,
                            count.to_string(),
                            FontId::proportional(10.0),
                            badge_fg,
                        );
                    }
                }
            });
        });
}

fn show_chat_row(ui: &mut Ui, chat: &ChatPreview, selected: bool, theme: &VoxyTheme) -> Response {
    let row_height = 64.0;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_height), Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();

        if selected {
            painter.rect_filled(rect, theme.radius, theme.bg_card);
        } else if response.hovered() {
            painter.rect_filled(rect, theme.radius, Palette::WHITE_ALPHA_03);
        }

        let avatar_size = 44.0;
        let avatar_center = Pos2::new(rect.left() + 4.0 + avatar_size * 0.5, rect.center().y);
        let avatar_r = avatar_size * 0.5;

        painter.circle_filled(avatar_center, avatar_r, theme.bg_avatar);

        if let Some(initials) = &chat.initials {
            painter.text(
                avatar_center,
                Align2::CENTER_CENTER,
                initials,
                FontId::proportional(15.0),
                theme.text_primary,
            );
        }

        if chat.online {
            let dot_r = 5.0;
            let dot_pos = avatar_center + Vec2::splat(avatar_r * 0.707);
            painter.circle_filled(dot_pos, dot_r + 2.0, theme.bg_canvas);
            painter.circle_filled(dot_pos, dot_r, theme.status_online);
        }

        let right_x = rect.right() - 6.0;
        let top_y = rect.top() + 14.0;
        let bot_y = rect.bottom() - 14.0;

        let time_left_x = if chat.pinned {
            let pill_w = 56.0;
            let pill_h = 20.0;
            let pill_rect = Rect::from_min_size(
                Pos2::new(right_x - pill_w, top_y - 3.0),
                Vec2::new(pill_w, pill_h),
            );
            painter.rect_filled(pill_rect, CornerRadius::same(10), theme.bg_element);
            paint_icon(
                painter,
                Rect::from_center_size(
                    Pos2::new(pill_rect.left() + 11.0, pill_rect.center().y),
                    Vec2::splat(10.0),
                ),
                VoxyIcon::Pin,
                theme.text_muted,
            );
            painter.text(
                Pos2::new(pill_rect.right() - 7.0, pill_rect.center().y),
                Align2::RIGHT_CENTER,
                &chat.timestamp,
                FontId::proportional(11.0),
                theme.text_muted,
            );
            pill_rect.left() - 6.0
        } else {
            let galley = painter.layout_no_wrap(
                chat.timestamp.clone(),
                FontId::proportional(11.0),
                theme.text_muted,
            );
            let x = right_x - galley.size().x;
            painter.galley(Pos2::new(x, top_y), galley, theme.text_muted);
            x - 6.0
        };

        match chat.receipt {
            ReadReceipt::Sent => {
                painter.text(
                    Pos2::new(time_left_x, top_y + 6.0),
                    Align2::RIGHT_CENTER,
                    "✓",
                    FontId::proportional(12.0),
                    theme.text_muted,
                );
            }
            ReadReceipt::Read => {
                painter.text(
                    Pos2::new(time_left_x, top_y + 6.0),
                    Align2::RIGHT_CENTER,
                    "✓✓",
                    FontId::proportional(12.0),
                    theme.accent,
                );
            }
            ReadReceipt::None => {}
        }

        if chat.unread_count > 0 {
            let badge_r = 9.0;
            let badge_center = Pos2::new(right_x - badge_r, bot_y - 4.0);
            let badge_bg = if chat.muted {
                theme.bg_element
            } else {
                theme.accent
            };
            let badge_fg = if chat.muted {
                theme.text_muted
            } else {
                theme.text_highlight
            };

            painter.circle_filled(badge_center, badge_r, badge_bg);
            painter.text(
                badge_center,
                Align2::CENTER_CENTER,
                chat.unread_count.to_string(),
                FontId::proportional(11.0),
                badge_fg,
            );
        }

        let text_x = rect.left() + avatar_size + 16.0;
        let title_galley = painter.layout_no_wrap(
            chat.title.clone(),
            FontId::proportional(14.5),
            theme.text_highlight,
        );
        let title_end_x = text_x + title_galley.size().x;
        painter.galley(
            Pos2::new(text_x, top_y - 1.0),
            title_galley,
            theme.text_highlight,
        );

        if chat.muted {
            paint_icon(
                painter,
                Rect::from_center_size(
                    Pos2::new(title_end_x + 12.0, top_y + 7.0),
                    Vec2::splat(12.0),
                ),
                VoxyIcon::SpeakerMute,
                theme.text_muted,
            );
        }

        if chat.is_typing {
            let t = ui.input(|i| i.time) as f32;
            let dot_count = ((t * 2.5) as usize % 3) + 1;
            let animated_label = format!("печатает{}", ".".repeat(dot_count));
            painter.text(
                Pos2::new(text_x, bot_y - 3.0),
                Align2::LEFT_CENTER,
                animated_label,
                FontId::proportional(13.0),
                theme.accent_muted,
            );
        } else {
            let mut cur_x = text_x;
            if let Some(sender) = &chat.sender_prefix {
                let s_galley = painter.layout_no_wrap(
                    format!("{} ", sender),
                    FontId::proportional(13.0),
                    theme.text_primary,
                );
                cur_x += s_galley.size().x;
                painter.galley(
                    Pos2::new(text_x, bot_y - 10.0),
                    s_galley,
                    theme.text_primary,
                );
            }

            let max_preview_w = (right_x - 28.0 - cur_x).max(40.0);
            let mut job = egui::text::LayoutJob::simple_singleline(
                chat.preview_text.clone(),
                FontId::proportional(13.0),
                theme.text_muted,
            );
            job.wrap.max_width = max_preview_w;
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;

            let preview_galley = painter.layout_job(job);
            painter.galley(
                Pos2::new(cur_x, bot_y - 10.0),
                preview_galley,
                theme.text_muted,
            );
        }
    }

    response
}

fn show_floating_bottom_nav(ui: &mut Ui, state: &mut ChatsScreenState, theme: &VoxyTheme) {
    let items = [
        (Some(BottomNavTab::Chats), VoxyIcon::Chat, "Чаты", Some(8)),
        (
            Some(BottomNavTab::Servers),
            VoxyIcon::Server,
            "Сервера",
            Some(2),
        ),
        (None, VoxyIcon::Settings, "Настройки", None),
    ];

    let bar_width = (ui.available_width() - 16.0).min(314.0);
    let offset_x = ((ui.available_width() - bar_width) * 0.5).max(0.0);

    ui.horizontal(|ui| {
        ui.add_space(offset_x);
        Frame::new()
            .fill(theme.bg_surface)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(18))
            .inner_margin(Margin::same(5))
            .show(ui, |ui| {
                let item_w = (bar_width - 18.0) / 3.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (tab_opt, icon, label, badge) in items {
                        let active = tab_opt.map(|t| state.active_nav == t).unwrap_or(false);
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(item_w, 46.0), Sense::click());

                        if resp.clicked() {
                            if let Some(t) = tab_opt {
                                state.active_nav = t;
                                state.narrow_dialog_open = false;
                            } else {
                                state.open_settings_requested = true;
                            }
                        }

                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            if active {
                                painter.rect_filled(
                                    rect,
                                    CornerRadius::same(13),
                                    Palette::GREEN_ALPHA_15,
                                );
                                painter.rect_stroke(
                                    rect,
                                    CornerRadius::same(13),
                                    Stroke::new(1.0, Palette::GREEN_ALPHA_35),
                                    StrokeKind::Inside,
                                );
                            }

                            let fg = if active {
                                theme.text_highlight
                            } else {
                                theme.text_muted
                            };

                            paint_icon(
                                painter,
                                Rect::from_center_size(
                                    Pos2::new(rect.center().x, rect.top() + 16.0),
                                    Vec2::splat(15.0),
                                ),
                                icon,
                                fg,
                            );

                            painter.text(
                                Pos2::new(rect.center().x, rect.bottom() - 10.0),
                                Align2::CENTER_CENTER,
                                label,
                                FontId::proportional(10.5),
                                fg,
                            );

                            if let Some(count) = badge {
                                let b_pos = Pos2::new(rect.center().x + 14.0, rect.top() + 10.0);
                                let b_bg = if active {
                                    theme.accent
                                } else {
                                    theme.bg_element
                                };
                                let b_fg = if active {
                                    theme.text_highlight
                                } else {
                                    theme.text_muted
                                };

                                painter.circle_filled(b_pos, 7.5, b_bg);
                                painter.text(
                                    b_pos,
                                    Align2::CENTER_CENTER,
                                    count.to_string(),
                                    FontId::proportional(9.5),
                                    b_fg,
                                );
                            }
                        }
                    }
                });
            });
    });
}
