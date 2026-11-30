use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, VoxyTextInput, WaveformStyle, voxy_audio_waveform,
    voxy_presence_avatar, voxy_status_tag,
};
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::{
    ChatMessageItem, ChatsScreenState, ConvKey, DataManager, MessageAttachment, ReactionKind,
    SearchContext, VoxyTheme,
};
use crate::voxy_ui::theme::Palette;
use lib_protocol::identifiers::MessageId;
use lib_utils::time::Duration;

pub fn draw_chat_conversation_pane(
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
    dm.ui().active_dialog_rect = Some([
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

            // 1. Header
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
                                dm.ui().popup_context_rect =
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
                                        super::list_items::paint_typing_dots(ui, theme.accent_muted);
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
                                        .color(if is_online {
                                            Color32::from_rgb(0x6b, 0x9e, 0x82)
                                        } else {
                                            theme.text_muted
                                        }),
                                    );
                                }
                            })
                            .response
                            .interact(Sense::click());

                        if is_group && header_info_resp.clicked() {
                            dm.ui().group_profile_overlay_chat_id = Some(chat_id);
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (call_r, call_resp) =
                                ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                            let call_bg = if dm.call().call.active && dm.call().call.chat_id == chat_id {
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
                                dm.ui().popup_context_rect =
                                    Some([cr.min.x, cr.min.y, cr.max.x, cr.max.y]);
                            }
                        });
                    }
                },
            );

            // 2. Separator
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
                dm.server().channel_staged_files
                    .get(&ch_id)
                    .map(|v| !v.is_empty())
                    .unwrap_or(false)
            } else {
                dm.chats().chat_staged_files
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

            let scroll_h = (content_h - staged_total_h - picker_total_h).max(20.0);

            let mut submitted_text: Option<String> = None;

            // 3. Messages scroll area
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

            // 4. Staged files strip
            if has_staged_here {
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, staged_gap_h),
                    Layout::top_down(Align::Min),
                    |_| {},
                );
                let staged_snapshot: Vec<(String, String)> = if is_server_channel {
                    dm.server().channel_staged_files
                        .get(&ch_id)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    dm.chats().chat_staged_files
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
                        if let Some(v) = dm.server().channel_staged_files.get_mut(&ch_id) {
                            if idx < v.len() {
                                v.remove(idx);
                            }
                        }
                    } else if let Some(v) = dm.chats().chat_staged_files.get_mut(&chat_id) {
                        if idx < v.len() {
                            v.remove(idx);
                        }
                    }
                }
            }

            // 5. File picker box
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
                                            for up in &dm.ui().upload_queue {
                                                if !matches!(up.state, crate::voxy_ui::TransferState::Failed) {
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
                                            for m in &dm.ui().media_gallery {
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
                        dm.server().channel_staged_files
                            .entry(ch_id)
                            .or_default()
                            .push(file_pair);
                    } else {
                        dm.chats().chat_staged_files
                            .entry(chat_id)
                            .or_default()
                            .push(file_pair);
                    }
                    state.attach_menu_chat_id = None;
                    state.attach_menu_open = false;
                }
            }

            // 6. Fixed bottom_gap + input_h
            ui.allocate_ui_with_layout(
                Vec2::new(inner_w, bottom_gap),
                Layout::top_down(Align::Min),
                |_| {},
            );

            let has_files_now = if is_server_channel {
                dm.server().channel_staged_files
                    .get(&ch_id)
                    .map(|v| !v.is_empty())
                    .unwrap_or(false)
            } else {
                dm.chats().chat_staged_files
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
                        &mut dm.ui().pane_context_mut(&key).draft
                    } else {
                        dm.chats().chat_drafts.entry(chat_id).or_default()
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
                    dm.server().channel_staged_files
                        .get_mut(&ch_id)
                        .map(std::mem::take)
                        .unwrap_or_default()
                } else {
                    dm.chats().chat_staged_files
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
                    let full_name = dm.auth().profile.full_name.clone();
                    dm.push_mention_notifications(chat_id, &full_name, &text);
                }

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
                    if let Some(chat) = dm.chats().chats.iter_mut().find(|c| c.id == chat_id) {
                        if !chat.is_typing {
                            chat.preview_text = text;
                        }
                        chat.timestamp = "Сейчас".into();
                    }
                }
            }
        });
}

/// Невидимый проход: измеряет сообщения окон, у которых ещё нет высоты.
pub fn measure_unseen_messages(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    key: crate::voxy_ui::ViewKey,
    frame: &mut crate::voxy_ui::ViewFrame,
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
    use crate::voxy_ui::{ViewKey, ViewReport};

    let key: ViewKey = (conv, ctx_num_id);
    let pass = ui.ctx().cumulative_pass_nr();
    let now = ui.input(|i| i.time);
    let mut frame = dm.begin_message_view(key, pass, now, ui.available_width());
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
                ui.label(RichText::new("Нет сообщений в этом чате.").color(theme.text_muted));
            });
        }
        for msg in frame.messages() {
            let top = ui.cursor().min.y - origin;
            if let Some(kind) = draw_message_bubble(ui, state, dm, msg, theme) {
                toggle = Some((msg.id, kind));
            }
            ui.add_space(6.0);
            positions.push((msg.id, top, ui.cursor().min.y - origin));
        }
        if frame.below_px > 0.0 {
            ui.allocate_space(Vec2::new(width, frame.below_px));
        }
    });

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
        dm.update_message(conv, id, |m| apply_reaction_toggle(&mut m.reactions, kind));
    }
    if needs_frame {
        ui.ctx().request_repaint();
    }
    if dm.history_pending() {
        ui.ctx()
            .request_repaint_after(Duration::from_millis(50));
    }
}

pub fn draw_message_bubble(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    msg: &ChatMessageItem,
    theme: &VoxyTheme,
) -> Option<ReactionKind> {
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
                nw: 14, ne: 14, sw: 14, se: 4,
            }
        } else {
            CornerRadius {
                nw: 14, ne: 14, se: 14, sw: 4,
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
                paint_icon(
                    ui.painter(),
                    r_rect.shrink(4.0),
                    kind.icon(),
                    kind.accent(theme),
                );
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

pub fn render_rich_message_text(ui: &mut Ui, dm: &mut DataManager, text: &str, theme: &VoxyTheme) {
    let my_handle = dm
        .auth().profile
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
                        dm.auth().profile.username.clone()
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

pub fn own_message(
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

pub fn draw_reaction_pill(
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
