use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use voxy_dock::ComponentCx;

use crate::voxy_ui::app::registry::{AppEnvState, SLOT_DOCK};
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{VoxyButton, voxy_presence_avatar, voxy_status_tag};
use crate::voxy_ui::theme::Palette;
use crate::voxy_ui::{
    ChatPreview, ChatTab, ChatsScreenState, ConvKey, DataManager, MessageAttachment, MessageView,
    PreviewMediaKind, ReactionKind, ReadReceipt, SearchContext, ServerChannelKind, VoxyTheme,
};

#[inline]
fn chats_slot_height(cx: &ComponentCx<'_, '_, AppEnvState<'_>>) -> f32 {
    let has_embedded = cx
        .env
        .world
        .embed_space(cx.host.id, SLOT_DOCK)
        .and_then(|sp| cx.env.world.tree(sp))
        .is_some_and(|t| !t.is_empty());

    if has_embedded {
        172.0
    } else if cx.env.world.is_dragging() {
        68.0
    } else {
        0.0
    }
}

fn render_chats_embed_slot(
    ui: &mut Ui,
    cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    slot_rect: Rect,
) {
    if !slot_rect.is_positive() {
        return;
    }
    let mut slot_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("chats_slot_box", cx.host.id))
            .max_rect(slot_rect)
            .layout(Layout::top_down(Align::LEFT)),
    );
    slot_ui.set_clip_rect(slot_rect);
    cx.embed(&mut slot_ui, SLOT_DOCK);
}

pub fn show_chat_list_column(
    ui: &mut Ui,
    cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    theme: &VoxyTheme,
    is_narrow: bool,
) {
    voxy_common::alloc_scope!("chat::list_col");
    {
        let app = &mut cx.env.state.app;
        super::popups::show_active_call_top_pill(ui, &mut app.chats, &mut app.data, theme);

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
                    app.chats.requested_search_context = Some(SearchContext::ChatList);
                    let cr = ui.clip_rect();
                    app.data.ui().popup_context_rect =
                        Some([cr.min.x, cr.min.y, cr.max.x, cr.max.y]);
                }
            });
        });

        ui.add_space(8.0);
        super::list_items::show_filter_tabs(ui, &mut app.chats, theme);
        ui.add_space(8.0);
    }

    let col_rect = ui.available_rect_before_wrap();
    let nav_h = 64.0;
    let slot_h = chats_slot_height(cx).min((col_rect.height() - nav_h - 90.0).max(0.0));

    let nav_y = (col_rect.max.y - nav_h).max(col_rect.min.y);
    let slot_top_y = (nav_y - slot_h).max(col_rect.min.y);

    let list_rect = Rect::from_min_max(col_rect.min, Pos2::new(col_rect.max.x, slot_top_y));
    let slot_rect = Rect::from_min_max(
        Pos2::new(col_rect.min.x, (slot_top_y + 4.0).min(nav_y)),
        Pos2::new(col_rect.max.x, (nav_y - 4.0).max(slot_top_y)),
    );
    let nav_rect = Rect::from_min_max(Pos2::new(col_rect.min.x, nav_y), col_rect.max);

    if list_rect.is_positive() {
        let mut list_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("chats_list_region", cx.host.id))
                .max_rect(list_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        list_ui.set_clip_rect(list_rect);

        let app = &mut cx.env.state.app;
        let state = &mut app.chats;
        let dm = &mut app.data;
        ScrollArea::vertical()
            .id_salt(("chats_sidebar_scroll", list_ui.id()))
            .auto_shrink([false, false])
            .show(&mut list_ui, |ui| {
                let mut clicked_id = None;

                let filtered: Vec<&ChatPreview> = dm
                    .chats()
                    .chats
                    .iter()
                    .filter(|c| match state.active_filter {
                        ChatTab::All => true,
                        other => c.category == other,
                    })
                    .collect();

                let pinned: Vec<&&ChatPreview> = filtered.iter().filter(|c| c.pinned).collect();
                let regular: Vec<&&ChatPreview> = filtered.iter().filter(|c| !c.pinned).collect();

                for chat in &pinned {
                    if super::list_items::show_chat_row(
                        ui,
                        chat,
                        state.selected_chat_id == Some(chat.id),
                        theme,
                    )
                    .clicked()
                    {
                        clicked_id = Some(chat.id);
                    }
                }

                if !pinned.is_empty() && !regular.is_empty() {
                    ui.add_space(6.0);
                    let (sep_rect, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().rect_filled(sep_rect, 0.0, theme.border_subtle);
                    ui.add_space(6.0);
                }

                for chat in regular {
                    if super::list_items::show_chat_row(
                        ui,
                        chat,
                        state.selected_chat_id == Some(chat.id),
                        theme,
                    )
                    .clicked()
                    {
                        clicked_id = Some(chat.id);
                    }
                }

                if let Some(id) = clicked_id {
                    state.main_chats_selected_id = Some(id);
                    state.selected_chat_id = Some(id);
                    dm.chats().selected_chat_id = Some(id);
                    dm.ui().green_outline_chat_id = Some(id);
                    if is_narrow {
                        state.narrow_dialog_open = true;
                    }
                    if let Some(c) = dm.chats().chats.iter_mut().find(|c| c.id == id) {
                        c.unread_count = 0;
                    }
                }
            });
    }

    if slot_h > 0.0 {
        render_chats_embed_slot(ui, cx, slot_rect);
    }

    if nav_rect.is_positive() {
        let mut nav_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("chats_nav_region", cx.host.id))
                .max_rect(nav_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        nav_ui.set_clip_rect(nav_rect);
        super::list_items::show_floating_bottom_nav(
            &mut nav_ui,
            &mut cx.env.state.app.chats,
            theme,
        );
    }

    // Занимаем всю высоту колонки, чтобы родительский layout знал конечный размер
    let _ = ui.allocate_rect(col_rect, Sense::hover());
}

pub fn show_servers_list_column(
    ui: &mut Ui,
    cx: &mut ComponentCx<'_, '_, AppEnvState<'_>>,
    theme: &VoxyTheme,
    is_narrow: bool,
) {
    voxy_common::alloc_scope!("chat::servers_col");
    {
        let app = &mut cx.env.state.app;
        super::popups::show_active_call_top_pill(ui, &mut app.chats, &mut app.data, theme);

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Сервера")
                    .size(21.0)
                    .strong()
                    .color(theme.text_highlight),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if app.data.server().server_list_collapsed {
                    if ui.add(VoxyButton::new("Список").ghost().small()).clicked() {
                        app.data.server().server_list_collapsed = false;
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
                    app.chats.requested_search_context = Some(SearchContext::Servers);
                    let cr = ui.clip_rect();
                    app.data.ui().popup_context_rect =
                        Some([cr.min.x, cr.min.y, cr.max.x, cr.max.y]);
                }
            });
        });

        ui.add_space(8.0);
    }

    // Фиксируем геометрию колонки ДО body, пока курсор в начале
    let col_rect = ui.available_rect_before_wrap();
    let slot_h = chats_slot_height(cx);
    let nav_bar_height = 66.0;

    let nav_y = (col_rect.max.y - nav_bar_height).max(col_rect.min.y);
    let slot_rect = Rect::from_min_max(
        Pos2::new(col_rect.min.x, (nav_y - slot_h - 6.0).max(col_rect.min.y)),
        Pos2::new(col_rect.max.x, (nav_y - 6.0).max(col_rect.min.y)),
    );
    let nav_rect = Rect::from_min_max(Pos2::new(col_rect.min.x, nav_y), col_rect.max);

    // Высота списка: всё между шапкой и слотом/навбаром
    let body_h = ((nav_y - col_rect.min.y) - slot_h - 12.0).max(100.0);

    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), body_h),
        Layout::top_down(Align::Min),
        |ui| {
            let app = &mut cx.env.state.app;
            let state = &mut app.chats;
            let dm = &mut app.data;
            if !dm.server().server_list_collapsed {
                ScrollArea::vertical()
                    .id_salt(("servers_full_list_scroll", ui.id()))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut pick_srv: Option<(u64, u64)> = None;
                        let servers = dm.server().servers.clone();
                        let selected_id = dm.server().selected_server_id;
                        for srv in &servers {
                            let selected = selected_id == Some(srv.id);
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
                            dm.server().selected_server_id = Some(sid);
                            dm.server().selected_server_channel_id = Some(cid);
                            dm.server().server_list_collapsed = true;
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
                                let servers = dm.server().servers.clone();
                                let selected_id = dm.server().selected_server_id;
                                for srv in &servers {
                                    let active = selected_id == Some(srv.id);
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
                                        dm.server().selected_server_id = Some(srv.id);
                                        if let Some(first_ch) = srv
                                            .channels
                                            .iter()
                                            .find(|c| c.kind == ServerChannelKind::Text)
                                            .or_else(|| srv.channels.first())
                                        {
                                            dm.server().selected_server_channel_id =
                                                Some(first_ch.id);
                                        }
                                    }
                                    ui.add_space(6.0);
                                }
                            });
                        });

                    let srv_idx = dm
                        .server()
                        .selected_server_id
                        .and_then(|id| dm.server().servers.iter().position(|s| s.id == id))
                        .unwrap_or(0);
                    let srv_name = dm.server().servers[srv_idx].name.clone();
                    let channels = dm.server().servers[srv_idx].channels.clone();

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
                                        let active =
                                            dm.server().selected_server_channel_id == Some(ch.id);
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
                                            dm.server().selected_server_channel_id = Some(ch.id);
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
                                    let active_speaker = dm.call().current_speaker_name(now);

                                    for ch in channels
                                        .iter()
                                        .filter(|c| c.kind == ServerChannelKind::Voice)
                                    {
                                        let active_v = dm.call().call.active
                                            && dm.call().call.chat_id == ch.id;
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
                                            for p in &dm.call().call.participants {
                                                if !users_to_show.contains(p) {
                                                    users_to_show.push(p.clone());
                                                }
                                            }
                                        }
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

    render_chats_embed_slot(ui, cx, slot_rect);

    if nav_rect.is_positive() {
        let mut nav_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("servers_nav_region", cx.host.id))
                .max_rect(nav_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        nav_ui.set_clip_rect(nav_rect);
        super::list_items::show_floating_bottom_nav(
            &mut nav_ui,
            &mut cx.env.state.app.chats,
            theme,
        );
    }

    // Занимаем всю высоту колонки, чтобы родительский layout знал конечный размер
    let _ = ui.allocate_rect(col_rect, Sense::hover());
}

pub fn show_server_channel_dialog_column(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    is_narrow: bool,
) {
    voxy_common::alloc_scope!("chat::channel_col");
    let Some(srv_idx) = dm.server().selected_server_index() else {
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

    let srv_name = dm.server().servers[srv_idx].name.clone();
    let selected_ch_id = dm.server().selected_server_channel_id;
    let channels: Vec<_> = dm.server().servers[srv_idx]
        .channels
        .iter()
        .cloned()
        .collect();
    let active_ch = channels
        .iter()
        .find(|c| Some(c.id) == selected_ch_id)
        .cloned()
        .or_else(|| channels.first().cloned());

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

    super::message_feed::draw_chat_conversation_pane(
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

pub fn show_active_dialog_column(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    theme: &VoxyTheme,
    is_narrow: bool,
) {
    voxy_common::alloc_scope!("chat::dialog_col");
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

    let active_chat_info = dm.chats().chats.iter().find(|c| c.id == chat_id).cloned();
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

    super::message_feed::draw_chat_conversation_pane(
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
