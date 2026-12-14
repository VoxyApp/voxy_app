use crate::voxy_ui::components::VoxyButton;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::theme::Palette;
use crate::voxy_ui::{
    ChatPreview, ChatTab, ChatsScreenState, DataManager, SearchContext, ServerChannelKind,
    VoxyTheme,
};
use egui::{
    Align, Align2, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::fmt::Write;
use voxy_common::str::StackStr;

/// Высота панели навигации — одна для списков чатов и серверов.
pub const NAV_BAR_H: f32 = 66.0;
/// Зазор между списком, встроенным слотом и панелью навигации.
const COLUMN_GAP: f32 = 6.0;

/// Геометрия левой колонки: общая для чатов и серверов, чтобы при переключении вкладки
/// навигация, слот и список не меняли размер и положение.
#[derive(Clone, Copy, Debug)]
pub struct ColumnGeometry {
    pub slot: Rect,
    pub nav: Rect,
    /// Нижняя граница области списка.
    pub body_bottom: f32,
}

pub fn column_geometry(col: Rect, slot_height: f32) -> ColumnGeometry {
    let nav_y = (col.max.y - NAV_BAR_H).max(col.min.y);
    let slot_h = slot_height.min((nav_y - col.min.y - 90.0 - 2.0 * COLUMN_GAP).max(0.0));
    let slot_bottom = (nav_y - COLUMN_GAP).max(col.min.y);
    let slot_top = (slot_bottom - slot_h).max(col.min.y);
    ColumnGeometry {
        slot: Rect::from_min_max(
            Pos2::new(col.min.x, slot_top),
            Pos2::new(col.max.x, slot_bottom),
        ),
        nav: Rect::from_min_max(Pos2::new(col.min.x, nav_y), col.max),
        body_bottom: if slot_h > 0.0 {
            (slot_top - COLUMN_GAP).max(col.min.y)
        } else {
            slot_bottom
        },
    }
}

/// Высота строки шапки списка («Чаты» + поиск): по ней тянется весь компонент.
const LIST_HEADER_H: f32 = 30.0;

/// Ручка перетаскивания под строкой шапки: создаётся до кнопок, поэтому клики по ним не
/// перехватывает, а пустое место шапки тянет весь компонент.
fn list_header_handle(ui: &mut Ui, state: &mut ChatsScreenState, host_id: u32) {
    let rect = Rect::from_min_size(
        ui.cursor().min,
        Vec2::new(ui.available_width(), LIST_HEADER_H),
    );
    let handle = ui.interact(
        rect,
        ui.id().with(("list_header_handle", host_id)),
        Sense::drag(),
    );
    // Выпуклая «ручка»: за эту шапку можно тянуть весь компонент.
    voxy_dock::paint_grip(ui, rect, handle.hovered() || handle.dragged());
    state.list_header_handle = Some(handle);
}

pub fn show_chat_list_column(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    host_id: u32,
    slot_height: f32,
    theme: &VoxyTheme,
    is_narrow: bool,
) -> (Rect, Rect, Rect) {
    voxy_common::alloc_scope!("chat::list_col");
    {
        super::popups::show_active_call_top_pill(ui, state, dm, theme);

        list_header_handle(ui, state, host_id);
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
                    dm.ui().popup_context_rect = Some([cr.min.x, cr.min.y, cr.max.x, cr.max.y]);
                }
            });
        });

        ui.add_space(8.0);
        super::list_items::show_filter_tabs(ui, state, theme);
        ui.add_space(8.0);
    }

    let col_rect = ui.available_rect_before_wrap();
    let geo = column_geometry(col_rect, slot_height);
    let (slot_rect, nav_rect) = (geo.slot, geo.nav);
    let list_rect = Rect::from_min_max(col_rect.min, Pos2::new(col_rect.max.x, geo.body_bottom));

    if list_rect.is_positive() {
        let mut list_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("chats_list_region", host_id))
                .max_rect(list_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        list_ui.set_clip_rect(list_rect);

        ScrollArea::vertical()
            .id_salt(("chats_sidebar_scroll", list_ui.id()))
            .auto_shrink([false, false])
            .show(&mut list_ui, |ui| {
                let mut clicked_id = None;
                // Shift + клик открывает чат в новой вкладке/панели, обычный клик — во внутренней
                // области рядом со списком.
                let mut shift_clicked = false;

                let active_filter = state.active_filter;
                let selected_id = state.selected_chat_id;
                let chats = &dm.chats().chats;
                let matches_filter = |c: &&ChatPreview| match active_filter {
                    ChatTab::All => true,
                    other => c.category == other,
                };
                let pinned = chats.iter().filter(matches_filter).filter(|c| c.pinned);
                let mut regular = chats
                    .iter()
                    .filter(matches_filter)
                    .filter(|c| !c.pinned)
                    .peekable();
                let mut had_pinned = false;

                let now = ui.input(|i| i.time);
                for chat in pinned {
                    had_pinned = true;
                    let selected = selected_id == Some(chat.id);
                    let resp = super::list_items::show_chat_row(ui, chat, selected, theme);
                    if chat.is_typing_at(now) && ui.is_rect_visible(resp.rect) {
                        state.has_visible_typing = true;
                    }
                    if resp.clicked() {
                        clicked_id = Some(chat.id);
                        shift_clicked = ui.input(|i| i.modifiers.shift);
                    }
                }

                if had_pinned && regular.peek().is_some() {
                    ui.add_space(6.0);
                    let (_, sep_rect) = ui.allocate_space(Vec2::new(ui.available_width(), 1.0));
                    ui.painter().rect_filled(sep_rect, 0.0, theme.border_subtle);
                    ui.add_space(6.0);
                }

                for chat in regular {
                    let selected = selected_id == Some(chat.id);
                    let resp = super::list_items::show_chat_row(ui, chat, selected, theme);
                    if chat.is_typing_at(now) && ui.is_rect_visible(resp.rect) {
                        state.has_visible_typing = true;
                    }
                    if resp.clicked() {
                        clicked_id = Some(chat.id);
                        shift_clicked = ui.input(|i| i.modifiers.shift);
                    }
                }

                if let Some(id) = clicked_id {
                    if shift_clicked {
                        state.open_chat_in_tab = Some(id);
                    } else {
                        state.main_chats_selected_id = Some(id);
                        state.selected_chat_id = Some(id);
                        dm.chats().selected_chat_id = Some(id);
                        dm.ui().green_outline_chat_id = Some(id);
                        if is_narrow {
                            state.narrow_dialog_open = true;
                        }
                    }
                    if let Some(c) = dm.chats().chats.iter_mut().find(|c| c.id == id) {
                        c.unread_count = 0;
                    }
                }
            });
    }

    (slot_rect, nav_rect, col_rect)
}

pub fn show_servers_list_column(
    ui: &mut Ui,
    state: &mut ChatsScreenState,
    dm: &mut DataManager,
    host_id: u32,
    slot_height: f32,
    theme: &VoxyTheme,
    is_narrow: bool,
) -> (Rect, Rect, Rect) {
    voxy_common::alloc_scope!("chat::servers_col");
    {
        super::popups::show_active_call_top_pill(ui, state, dm, theme);

        list_header_handle(ui, state, host_id);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Сервера")
                    .size(21.0)
                    .strong()
                    .color(theme.text_highlight),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if dm.server().server_list_collapsed
                    && ui.add(VoxyButton::new("Список").ghost().small()).clicked()
                {
                    dm.server().server_list_collapsed = false;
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
                    dm.ui().popup_context_rect = Some([cr.min.x, cr.min.y, cr.max.x, cr.max.y]);
                }
            });
        });

        ui.add_space(8.0);
    }

    // Фиксируем геометрию колонки ДО body, пока курсор в начале
    let col_rect = ui.available_rect_before_wrap();
    let geo = column_geometry(col_rect, slot_height);
    let (slot_rect, nav_rect) = (geo.slot, geo.nav);

    // Высота списка: всё между шапкой и слотом/навбаром
    let body_h = (geo.body_bottom - col_rect.min.y).max(100.0);

    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), body_h),
        Layout::top_down(Align::Min),
        |ui| {
            if !dm.server().server_list_collapsed {
                ScrollArea::vertical()
                    .id_salt(("servers_full_list_scroll", ui.id()))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut pick_srv: Option<(u64, u64)> = None;
                        let selected_id = dm.server().selected_server_id;
                        for srv in &dm.server().servers {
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
                                srv.badge.as_str(),
                                FontId::proportional(14.0),
                                theme.text_highlight,
                            );

                            ui.painter().text(
                                Pos2::new(row_r.left() + 58.0, row_r.top() + 14.0),
                                Align2::LEFT_TOP,
                                srv.name.as_str(),
                                FontId::proportional(14.5),
                                theme.text_highlight,
                            );
                            let mut sub_buf = StackStr::<64>::new();
                            let _ = write!(
                                sub_buf,
                                "{} участников • {} каналов",
                                srv.members_online,
                                srv.channels.len()
                            );
                            ui.painter().text(
                                Pos2::new(row_r.left() + 58.0, row_r.top() + 34.0),
                                Align2::LEFT_TOP,
                                sub_buf.as_str(),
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

                    let mut pick_rail_srv: Option<(u64, Option<u64>)> = None;
                    Frame::new()
                        .fill(theme.bg_surface)
                        .stroke(Stroke::new(1.0, theme.border_subtle))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(4))
                        .show(ui, |ui| {
                            ui.set_width(rail_w - 8.0);
                            ui.set_height((body_h - 10.0).max(80.0));
                            ui.vertical_centered(|ui| {
                                let selected_id = dm.server().selected_server_id;
                                for srv in &dm.server().servers {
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
                                        srv.badge.as_str(),
                                        FontId::proportional(11.5),
                                        theme.text_highlight,
                                    );
                                    if c_resp.clicked() {
                                        let first_ch = srv
                                            .channels
                                            .iter()
                                            .find(|c| c.kind == ServerChannelKind::Text)
                                            .or_else(|| srv.channels.first())
                                            .map(|c| c.id);
                                        pick_rail_srv = Some((srv.id, first_ch));
                                    }
                                    ui.add_space(6.0);
                                }
                            });
                        });

                    if let Some((sid, first_ch)) = pick_rail_srv {
                        dm.server().selected_server_id = Some(sid);
                        if let Some(cid) = first_ch {
                            dm.server().selected_server_channel_id = Some(cid);
                        }
                    }

                    let srv_idx = dm
                        .server()
                        .selected_server_id
                        .and_then(|id| dm.server().servers.iter().position(|s| s.id == id))
                        .unwrap_or(0);
                    let selected_ch = dm.server().selected_server_channel_id;
                    let mut pick_channel: Option<u64> = None;
                    let mut picked_voice_user: Option<(String, [f32; 2])> = None;
                    let now = ui.input(|i| i.time);
                    let active_speaker = dm.call().current_speaker_name(now);
                    let active_call_active = dm.call().call.active;
                    let active_call_chat_id = dm.call().call.chat_id;

                    ui.allocate_ui_with_layout(
                        Vec2::new(ch_col_w, body_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ScrollArea::vertical()
                                .id_salt(("server_collapsed_channels_scroll", srv_idx, ui.id()))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(dm.server().servers[srv_idx].name.as_str())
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

                                    for ch in dm.server().servers[srv_idx]
                                        .channels
                                        .iter()
                                        .filter(|c| c.kind == ServerChannelKind::Text)
                                    {
                                        let active = selected_ch == Some(ch.id);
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
                                        let mut ch_lbl = StackStr::<64>::new();
                                        let _ = write!(ch_lbl, "#  {}", ch.name);
                                        ui.painter().text(
                                            Pos2::new(r.left() + 10.0, r.center().y),
                                            Align2::LEFT_CENTER,
                                            ch_lbl.as_str(),
                                            FontId::proportional(13.0),
                                            if active {
                                                theme.text_highlight
                                            } else {
                                                theme.text_primary
                                            },
                                        );
                                        if resp.clicked() {
                                            pick_channel = Some(ch.id);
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

                                    let voice_ch_count =
                                        dm.server().servers[srv_idx].channels.len();
                                    for ch_idx in 0..voice_ch_count {
                                        if dm.server().servers[srv_idx].channels[ch_idx].kind
                                            != ServerChannelKind::Voice
                                        {
                                            continue;
                                        }
                                        let ch_id =
                                            dm.server().servers[srv_idx].channels[ch_idx].id;
                                        let active_v =
                                            active_call_active && active_call_chat_id == ch_id;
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
                                            dm.server().servers[srv_idx].channels[ch_idx]
                                                .name
                                                .as_str(),
                                            FontId::proportional(13.0),
                                            theme.text_highlight,
                                        );
                                        if resp.clicked() {
                                            let srv_ref = &dm.server().servers[srv_idx];
                                            state.start_server_call = Some((
                                                ch_id,
                                                format!(
                                                    "{} • {}",
                                                    srv_ref.name, srv_ref.channels[ch_idx].name
                                                ),
                                            ));
                                        }

                                        let mut draw_voice_user = |u: &str| {
                                            let is_spk =
                                                active_v && active_speaker.as_deref() == Some(u);
                                            let (row_r, u_resp) = ui.allocate_exact_size(
                                                Vec2::new(
                                                    (ui.available_width() - 18.0).max(80.0),
                                                    24.0,
                                                ),
                                                Sense::click(),
                                            );
                                            let draw_r = Rect::from_min_size(
                                                Pos2::new(row_r.left() + 18.0, row_r.top()),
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
                                            let av_c =
                                                Pos2::new(draw_r.left() + 13.0, draw_r.center().y);
                                            ui.painter().circle_filled(av_c, 9.0, theme.bg_avatar);
                                            if is_spk {
                                                ui.painter().circle_stroke(
                                                    av_c,
                                                    9.5,
                                                    Stroke::new(1.5, theme.status_online),
                                                );
                                            }
                                            let mut init = StackStr::<12>::new();
                                            for c in u.chars().take(2) {
                                                let _ = write!(init, "{c}");
                                            }
                                            ui.painter().text(
                                                av_c,
                                                Align2::CENTER_CENTER,
                                                init.as_str(),
                                                FontId::proportional(9.5),
                                                theme.text_highlight,
                                            );
                                            ui.painter().text(
                                                Pos2::new(av_c.x + 15.0, draw_r.center().y),
                                                Align2::LEFT_CENTER,
                                                u,
                                                FontId::proportional(11.5),
                                                if u_resp.hovered() || is_spk {
                                                    theme.text_highlight
                                                } else {
                                                    theme.text_muted
                                                },
                                            );
                                            if u_resp.clicked() {
                                                let c = draw_r.center();
                                                picked_voice_user =
                                                    Some((u.to_owned(), [c.x, c.y]));
                                            }
                                            ui.add_space(2.0);
                                        };

                                        let active_users_len = dm.server().servers[srv_idx]
                                            .channels[ch_idx]
                                            .active_users
                                            .len();
                                        for u_idx in 0..active_users_len {
                                            draw_voice_user(
                                                dm.server().servers[srv_idx].channels[ch_idx]
                                                    .active_users[u_idx]
                                                    .as_str(),
                                            );
                                        }
                                        if active_v {
                                            let part_len = dm.call().call.participants.len();
                                            for p_idx in 0..part_len {
                                                let mut part_name = StackStr::<64>::new();
                                                let _ = write!(
                                                    part_name,
                                                    "{}",
                                                    dm.call().call.participants[p_idx].as_str()
                                                );
                                                let already_in_ch = dm.server().servers[srv_idx]
                                                    .channels[ch_idx]
                                                    .active_users
                                                    .iter()
                                                    .any(|u| u.as_str() == part_name.as_str());
                                                if !already_in_ch {
                                                    draw_voice_user(part_name.as_str());
                                                }
                                            }
                                        }

                                        ui.add_space(4.0);
                                    }
                                });
                        },
                    );

                    if let Some(cid) = pick_channel {
                        dm.server().selected_server_channel_id = Some(cid);
                        if is_narrow {
                            state.narrow_dialog_open = true;
                        }
                    }
                    if let Some((uname, pos)) = picked_voice_user {
                        dm.inspect_user_at(&uname, Some(pos));
                    }
                });
            }
        },
    );

    (slot_rect, nav_rect, col_rect)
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

    let selected_ch_id = dm.server().selected_server_channel_id;
    let (srv_name, active_ch) = {
        let srv = &dm.server().servers[srv_idx];
        let ch = srv
            .channels
            .iter()
            .find(|c| Some(c.id) == selected_ch_id)
            .or_else(|| srv.channels.first())
            .map(|c| (c.id, c.name.clone()));
        (srv.name.clone(), ch)
    };

    let Some((ch_id, ch_title)) = active_ch else {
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

    super::message_feed::draw_chat_conversation_pane(
        ui, state, dm, theme, is_narrow, true, srv_idx, ch_id, &ch_title, &srv_name, 0, "", false,
        false, false, 0,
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

    let now = ui.input(|i| i.time);
    // Нужные поля берём по ссылке: раньше каждую панель на каждом кадре клонировали целиком
    // `ChatPreview` (заголовок, превью, список участников) ради пяти значений.
    let (title, is_online, is_typing, is_group, members_count) =
        match dm.chats().chats.iter().find(|c| c.id == chat_id) {
            Some(c) => (
                c.title.clone(),
                c.online,
                c.is_typing_at(now),
                c.is_group,
                c.members.len(),
            ),
            None => ("Диалог".to_owned(), false, false, false, 0),
        };
    if is_typing {
        state.has_visible_typing = true;
    }

    super::message_feed::draw_chat_conversation_pane(
        ui,
        state,
        dm,
        theme,
        is_narrow,
        false,
        0,
        0,
        "",
        "",
        chat_id,
        &title,
        is_online,
        is_typing,
        is_group,
        members_count,
    );
}

#[cfg(test)]
mod geometry_tests {
    use super::*;

    fn col() -> Rect {
        Rect::from_min_max(Pos2::new(10.0, 100.0), Pos2::new(310.0, 700.0))
    }

    #[test]
    fn nav_bar_is_identical_for_any_slot_height() {
        let a = column_geometry(col(), 0.0);
        let b = column_geometry(col(), 172.0);
        assert_eq!(a.nav, b.nav);
        assert_eq!(a.nav.height(), NAV_BAR_H);
    }

    #[test]
    fn body_slot_and_nav_do_not_overlap() {
        for slot_h in [0.0, 68.0, 172.0, 10_000.0] {
            let g = column_geometry(col(), slot_h);
            assert!(g.body_bottom <= g.slot.top() + 0.01 || g.slot.height() == 0.0);
            assert!(g.slot.bottom() <= g.nav.top() + 0.01);
        }
    }

    #[test]
    fn slot_is_clamped_to_keep_room_for_the_list() {
        let g = column_geometry(col(), 10_000.0);
        assert!(g.body_bottom - col().top() >= 89.0);
    }
}
