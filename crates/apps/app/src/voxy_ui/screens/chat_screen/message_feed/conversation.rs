use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{PresenceStatus, VoxyButton, VoxyTextInput, voxy_presence_avatar};
use crate::voxy_ui::theme::VoxyTheme;
use crate::voxy_ui::{ChatsScreenState, ConvKey, DataManager, MessageAttachment, SearchContext};
use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use lib_protocol::identifiers::MessageId;
use std::fmt::Write;
use voxy_common::str::StackStr;

#[allow(clippy::too_many_arguments)]
pub fn draw_chat_conversation_pane(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    is_narrow: bool,
    is_server_channel: bool,
    srv_idx: usize,
    ch_id: u64,
    ch_title: &str,
    srv_name: &str,
    chat_id: u64,
    title: &str,
    is_online: bool,
    is_typing: bool,
    is_group: bool,
    members_count: usize,
) {
    voxy_common::alloc_scope!("feed::conv_pane");
    let mut initials = StackStr::<12>::new();
    for ch in title.chars().take(2) {
        let _ = write!(initials, "{ch}");
    }

    let pane_total_h = ui.available_height().max(140.0);
    let flat = state.dialog_flat;
    let frame_margin: f32 = if flat { 0.0 } else { 10.0 };
    let usable_h = (pane_total_h - 2.0 * frame_margin).max(100.0);

    let header_h: f32 = 34.0;
    let sep_h: f32 = 8.0;
    let input_h: f32 = 34.0;
    let bottom_gap: f32 = 4.0;

    let pane_full_rect = ui.max_rect();
    dm.ui().active_dialog_rect = Some([
        pane_full_rect.min.x,
        pane_full_rect.min.y,
        pane_full_rect.max.x,
        pane_full_rect.max.y,
    ]);

    let (pane_fill, pane_stroke, pane_radius) = if flat {
        (Color32::TRANSPARENT, Stroke::NONE, 0)
    } else {
        (theme.bg_surface, Stroke::new(1.0, theme.border_subtle), 12)
    };
    Frame::new()
        .fill(pane_fill)
        .stroke(pane_stroke)
        .corner_radius(CornerRadius::same(pane_radius))
        .inner_margin(Margin::same(frame_margin as i8))
        .show(ui, |ui| {
            let inner_w = ui.available_width();
            ui.set_width(inner_w);
            ui.set_min_height(usable_h);
            ui.set_max_height(usable_h);
            let feed_spacing = ui.spacing().item_spacing;
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);

            // 1. Header
            {
                let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(inner_w, header_h));
                let handle = ui.interact(rect, ui.id().with("dialog_header_handle"), Sense::drag());
                voxy_dock::paint_grip(ui, rect, handle.hovered() || handle.dragged());
                if is_narrow {
                    state.list_header_handle = Some(handle);
                } else {
                    state.dialog_header_handle = Some(handle);
                }
            }
            {
                voxy_common::alloc_scope!("conv::header");
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, header_h),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        if is_server_channel {
                            if is_narrow && ui.add(VoxyButton::new("< Каналы").small()).clicked()
                            {
                                state.narrow_dialog_open = false;
                            }
                            let mut ch_header = StackStr::<96>::new();
                            let _ = write!(ch_header, "# {ch_title}");
                            ui.label(
                                RichText::new(ch_header.as_str())
                                    .strong()
                                    .size(15.0)
                                    .color(theme.text_highlight),
                            );
                            let mut srv_header = StackStr::<96>::new();
                            let _ = write!(srv_header, "• {srv_name}");
                            ui.label(
                                RichText::new(srv_header.as_str())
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
                            if is_narrow && ui.add(VoxyButton::new("< Чаты").small()).clicked()
                            {
                                state.narrow_dialog_open = false;
                            }
                            voxy_presence_avatar(
                                ui,
                                initials.as_str(),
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
                                        RichText::new(title)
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
                                            super::super::list_items::paint_typing_dots(
                                                ui,
                                                theme.accent_muted,
                                            );
                                        });
                                    } else if is_group {
                                        let mut grp_buf = StackStr::<64>::new();
                                        let _ = write!(
                                            grp_buf,
                                            "{members_count} участников • профиль группы"
                                        );
                                        ui.label(
                                            RichText::new(grp_buf.as_str())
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
                                dm.ui().group_profile_overlay_chat_id = Some(chat_id);
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (call_r, call_resp) =
                                    ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                                let call_bg =
                                    if dm.call().call.active && dm.call().call.chat_id == chat_id {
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
                                    state.start_call_for_chat = Some((chat_id, title.to_owned()));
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
            }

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
                dm.server()
                    .channel_staged_files
                    .get(&ch_id)
                    .is_some_and(|v| !v.is_empty())
            } else {
                dm.chats()
                    .chat_staged_files
                    .get(&chat_id)
                    .is_some_and(|v| !v.is_empty())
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

            // Сначала резервируем всё, что рисуется под сообщениями (поле ввода, вложения, зазор), и
            // только остаток отдаём ленте: поле ввода больше не обрезается снизу.
            let reserved_below = staged_total_h + picker_total_h + bottom_gap + input_h;
            let scroll_h = (ui.available_height() - reserved_below).max(20.0);

            let mut submitted_text: Option<String> = None;

            // 3. Messages scroll area
            ui.allocate_ui_with_layout(
                Vec2::new(inner_w, scroll_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing = feed_spacing;
                    let conv = if is_server_channel {
                        ConvKey::Channel {
                            server_idx: srv_idx,
                            channel_id: ch_id,
                        }
                    } else {
                        ConvKey::Chat(chat_id)
                    };
                    super::draw_message_feed(
                        ui,
                        state,
                        dm,
                        theme,
                        conv,
                        ctx_num_id,
                        is_server_channel,
                    );
                },
            );

            // 4. Staged files strip
            if has_staged_here {
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, staged_gap_h),
                    Layout::top_down(Align::Min),
                    |_| {},
                );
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
                                    let staged_slice: &[(String, String)] = if is_server_channel {
                                        dm.server()
                                            .channel_staged_files
                                            .get(&ch_id)
                                            .map(Vec::as_slice)
                                            .unwrap_or(&[])
                                    } else {
                                        dm.chats()
                                            .chat_staged_files
                                            .get(&chat_id)
                                            .map(Vec::as_slice)
                                            .unwrap_or(&[])
                                    };
                                    for (idx, (fname, fsize)) in staged_slice.iter().enumerate() {
                                        Frame::new()
                                            .fill(theme.bg_element)
                                            .stroke(Stroke::new(1.0, theme.border_subtle))
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(8, 2))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    let mut lbl = StackStr::<96>::new();
                                                    let _ = write!(lbl, "{fname} ({fsize})");
                                                    ui.label(
                                                        RichText::new(lbl.as_str())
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
                        if let Some(v) = dm.server().channel_staged_files.get_mut(&ch_id)
                            && idx < v.len()
                        {
                            v.remove(idx);
                        }
                    } else if let Some(v) = dm.chats().chat_staged_files.get_mut(&chat_id)
                        && idx < v.len()
                    {
                        v.remove(idx);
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
                                                if !matches!(
                                                    up.state,
                                                    crate::voxy_ui::TransferState::Failed
                                                ) {
                                                    let mut lbl = StackStr::<96>::new();
                                                    let _ = write!(
                                                        lbl,
                                                        "{} • {}",
                                                        up.name, up.size_label
                                                    );
                                                    if ui
                                                        .add(VoxyButton::new(lbl.as_str()).small())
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
                                                    let mut lbl = StackStr::<96>::new();
                                                    let _ = write!(
                                                        lbl,
                                                        "{} • {}",
                                                        m.name, m.size_label
                                                    );
                                                    if ui
                                                        .add(VoxyButton::new(lbl.as_str()).small())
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
                        dm.server()
                            .channel_staged_files
                            .entry(ch_id)
                            .or_default()
                            .push(file_pair);
                    } else {
                        dm.chats()
                            .chat_staged_files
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
                dm.server()
                    .channel_staged_files
                    .get(&ch_id)
                    .is_some_and(|v| !v.is_empty())
            } else {
                dm.chats()
                    .chat_staged_files
                    .get(&chat_id)
                    .is_some_and(|v| !v.is_empty())
            };

            {
                voxy_common::alloc_scope!("conv::input");
                ui.allocate_ui_with_layout(
                    Vec2::new(inner_w, input_h),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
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

                        let send_btn_w = 86.0;
                        let input_w =
                            (ui.available_width() - send_btn_w - ui.spacing().item_spacing.x)
                                .max(40.0);

                        let mut placeholder_buf = StackStr::<96>::new();
                        let placeholder = if is_server_channel {
                            let _ = write!(placeholder_buf, "Написать в #{ch_title}...");
                            placeholder_buf.as_str()
                        } else {
                            "Сообщение или @user для упоминания..."
                        };

                        let mut ch_key_buf = StackStr::<32>::new();
                        let draft_ref = if is_server_channel {
                            let _ = write!(ch_key_buf, "channel_{ch_id}");
                            &mut dm.ui().pane_context_mut(ch_key_buf.as_str()).draft
                        } else {
                            dm.chats().chat_drafts.entry(chat_id).or_default()
                        };

                        let resp = VoxyTextInput::new(draft_ref)
                            .id_salt(("unified_chat_input", ui.id(), ctx_num_id, is_server_channel))
                            .placeholder(placeholder)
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
                            resp.request_focus();
                        }
                    },
                );
            }

            if let Some(text) = submitted_text {
                let files = if is_server_channel {
                    dm.server()
                        .channel_staged_files
                        .get_mut(&ch_id)
                        .map(std::mem::take)
                        .unwrap_or_default()
                } else {
                    dm.chats()
                        .chat_staged_files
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

                if !is_server_channel {
                    let now = ui.input(|i| i.time);
                    if let Some(chat) = dm.chats().chats.iter_mut().find(|c| c.id == chat_id) {
                        if !chat.is_typing_at(now) {
                            chat.preview_text = text.clone();
                        }
                        chat.timestamp = "Сейчас".into();
                    }
                }

                if files.is_empty() {
                    dm.push_message(conv, |id| own_message(id, text, None));
                } else {
                    let mut first_body = Some(text);
                    for (fname, fsize) in files {
                        let body = first_body.take().unwrap_or_else(|| fname.clone());
                        let attachment = MessageAttachment::File {
                            name: fname,
                            size_label: fsize,
                        };
                        dm.push_message(conv, |id| own_message(id, body, Some(attachment)));
                    }
                }
            }
        });
}

pub fn own_message(
    id: MessageId,
    text: String,
    attachment: Option<MessageAttachment>,
) -> crate::voxy_ui::ChatMessageItem {
    crate::voxy_ui::ChatMessageItem {
        id,
        author: "Вы".into(),
        is_own: true,
        text,
        timestamp: "Сейчас".into(),
        attachment,
        reactions: vec![],
        rev: 0,
    }
}
