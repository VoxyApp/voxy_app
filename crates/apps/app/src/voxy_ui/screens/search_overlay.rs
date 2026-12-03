use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{
    PresenceStatus, VoxyButton, VoxyPillSlider, VoxyTextInput, voxy_checkbox, voxy_empty_state,
    voxy_presence_avatar, voxy_status_tag, voxy_switch,
};
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use crate::voxy_ui::{
    AppScreen, AuthState, DataManager, ScreenNavAction, SearchContext, ServerChannelKind,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};

/// Встроенный / панельный контекстный поиск (без вызова Area изнутри вложенных панелей)
pub fn show_search_overlay_drawer(
    ui: &mut Ui,
    dm: &mut DataManager,
    open: &mut bool,
) -> Option<ScreenNavAction> {
    voxy_common::alloc_scope!("screen::search_drawer");
    if !*open {
        return None;
    }

    let mut nav = None;
    let theme = VoxyTheme::current(ui);

    Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.5, theme.accent))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            let ctx_title = dm.ui().search_context.title(&dm.chats().chats);
            ui.horizontal(|ui| {
                voxy_status_tag(ui, &ctx_title, theme.accent);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(VoxyButton::new("Закрыть").ghost().small()).clicked() {
                        *open = false;
                    }
                });
            });

            ui.add_space(8.0);
            let placeholder = match dm.ui().search_context {
                SearchContext::ChatList => "Поиск по названиям и сообщениям чатов...",
                SearchContext::SingleChat(_) => "Поиск сообщений внутри этого чата...",
                SearchContext::Servers => "Поиск сообщений, каналов и серверов...",
                SearchContext::GlobalEverywhere => {
                    "Поиск по пользователям (@user или имя) и чатам..."
                }
            };
            VoxyTextInput::new(&mut dm.ui().search_query)
                .search()
                .placeholder(placeholder)
                .show(ui);

            ui.separator();

            ScrollArea::vertical()
                .id_salt(("search_results_scroll", ui.id()))
                .max_height(320.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let q = dm.ui().search_query.trim().to_lowercase();

                    match dm.ui().search_context {
                        SearchContext::SingleChat(target_cid) => {
                            let msgs = dm
                                .chats()
                                .messages_by_chat
                                .get(&target_cid)
                                .cloned()
                                .unwrap_or_default();
                            let hits: Vec<_> = msgs
                                .into_values()
                                .filter(|m| {
                                    q.is_empty()
                                        || m.text.to_lowercase().contains(&q)
                                        || m.author.to_lowercase().contains(&q)
                                })
                                .collect();

                            if hits.is_empty() {
                                let _ = voxy_empty_state(
                                    ui,
                                    VoxyIcon::Search,
                                    "В этом чате ничего не найдено",
                                    "Попробуйте другой запрос",
                                    None,
                                );
                            } else {
                                for m in hits {
                                    let resp = Frame::new()
                                        .fill(theme.bg_card)
                                        .stroke(Stroke::new(1.0, theme.border_subtle))
                                        .corner_radius(theme.radius)
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&m.author)
                                                        .strong()
                                                        .size(12.5)
                                                        .color(theme.accent_light),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(&m.timestamp)
                                                                .size(10.5)
                                                                .color(theme.text_muted),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.label(
                                                RichText::new(&m.text)
                                                    .size(12.5)
                                                    .color(theme.text_primary),
                                            );
                                        })
                                        .response
                                        .interact(Sense::click());
                                    if resp.clicked() {
                                        *open = false;
                                        nav = Some(ScreenNavAction::OpenChat(target_cid));
                                    }
                                    ui.add_space(4.0);
                                }
                            }
                        }

                        SearchContext::ChatList => {
                            let mut found_any = false;
                            let chats = dm.chats().chats.clone();
                            let msgs_by_chat = dm.chats().messages_by_chat.clone();
                            for chat in &chats {
                                let chat_matches = q.is_empty()
                                    || chat.title.to_lowercase().contains(&q)
                                    || chat.preview_text.to_lowercase().contains(&q);
                                let matching_msg = msgs_by_chat
                                    .get(&chat.id)
                                    .and_then(|list| {
                                        list.values().find(|m| {
                                            !q.is_empty() && m.text.to_lowercase().contains(&q)
                                        })
                                    })
                                    .map(|m| m.text.clone());

                                if !chat_matches && matching_msg.is_none() {
                                    continue;
                                }
                                found_any = true;
                                let subtitle =
                                    matching_msg.unwrap_or_else(|| chat.preview_text.clone());
                                let resp = Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(&chat.title)
                                                    .strong()
                                                    .size(13.0)
                                                    .color(theme.text_highlight),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(&chat.timestamp)
                                                            .size(10.5)
                                                            .color(theme.text_muted),
                                                    );
                                                },
                                            );
                                        });
                                        ui.label(
                                            RichText::new(&subtitle)
                                                .size(12.0)
                                                .color(theme.text_muted),
                                        );
                                    })
                                    .response
                                    .interact(Sense::click());
                                if resp.clicked() {
                                    *open = false;
                                    nav = Some(ScreenNavAction::OpenChat(chat.id));
                                }
                                ui.add_space(4.0);
                            }

                            if !found_any {
                                let _ = voxy_empty_state(
                                    ui,
                                    VoxyIcon::Search,
                                    "Чаты не найдены",
                                    "Измените поисковый запрос",
                                    None,
                                );
                            }
                        }

                        SearchContext::Servers => {
                            let mut msg_results = Vec::new();
                            for srv in &dm.server().servers {
                                for ch in &srv.channels {
                                    if let Some(msgs) = srv.messages_by_channel.get(&ch.id) {
                                        for m in msgs.values() {
                                            let hit = q.is_empty()
                                                || m.text.to_lowercase().contains(&q)
                                                || m.author.to_lowercase().contains(&q)
                                                || ch.name.to_lowercase().contains(&q)
                                                || srv.name.to_lowercase().contains(&q);
                                            if hit {
                                                msg_results.push((
                                                    srv.id,
                                                    srv.name.clone(),
                                                    ch.id,
                                                    ch.name.clone(),
                                                    m.author.clone(),
                                                    m.text.clone(),
                                                    m.timestamp.clone(),
                                                ));
                                            }
                                        }
                                    }
                                }
                            }

                            let mut pick_srv_ch: Option<(u64, u64)> = None;
                            if msg_results.is_empty() {
                                let _ = voxy_empty_state(
                                    ui,
                                    VoxyIcon::Search,
                                    "Сообщения на серверах не найдены",
                                    "Попробуйте другой запрос",
                                    None,
                                );
                            } else {
                                for (sid, sname, cid, cname, author, mtext, ts) in msg_results {
                                    let resp = Frame::new()
                                        .fill(theme.bg_card)
                                        .stroke(Stroke::new(1.0, theme.border_subtle))
                                        .corner_radius(theme.radius)
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                voxy_status_tag(ui, &sname, theme.accent);
                                                ui.label(
                                                    RichText::new(format!("# {cname}"))
                                                        .strong()
                                                        .size(12.5)
                                                        .color(theme.accent_light),
                                                );
                                                ui.label(
                                                    RichText::new(format!("• {author}"))
                                                        .size(11.5)
                                                        .color(theme.text_muted),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(&ts)
                                                                .size(10.5)
                                                                .color(theme.text_muted),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(3.0);
                                            ui.label(
                                                RichText::new(&mtext)
                                                    .size(12.5)
                                                    .color(theme.text_primary),
                                            );
                                        })
                                        .response
                                        .interact(Sense::click());
                                    if resp.clicked() {
                                        pick_srv_ch = Some((sid, cid));
                                    }
                                    ui.add_space(4.0);
                                }
                            }

                            if let Some((sid, cid)) = pick_srv_ch {
                                dm.server().selected_server_id = Some(sid);
                                dm.server().selected_server_channel_id = Some(cid);
                                dm.server().server_list_collapsed = true;
                                *open = false;
                                nav = Some(ScreenNavAction::OpenScreen(AppScreen::Servers));
                            }
                        }

                        SearchContext::GlobalEverywhere => {
                            ui.label(
                                RichText::new("ПОЛЬЗОВАТЕЛИ")
                                    .size(10.5)
                                    .strong()
                                    .color(theme.text_muted),
                            );
                            ui.add_space(4.0);
                            for c in &dm.chats().contacts {
                                if !q.is_empty()
                                    && !c.name.to_lowercase().contains(&q)
                                    && !c.username.to_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                let resp = Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            voxy_presence_avatar(
                                                ui,
                                                &c.initials,
                                                28.0,
                                                if c.online {
                                                    PresenceStatus::Online
                                                } else {
                                                    PresenceStatus::Offline
                                                },
                                            );
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new(&c.name)
                                                        .strong()
                                                        .size(13.0)
                                                        .color(theme.text_highlight),
                                                );
                                                ui.label(
                                                    RichText::new(&c.username)
                                                        .size(11.5)
                                                        .color(theme.accent_light),
                                                );
                                            });
                                        });
                                    })
                                    .response
                                    .interact(Sense::click());
                                if resp.clicked() {
                                    let target = c.linked_chat_id.unwrap_or(c.id);
                                    *open = false;
                                    nav = Some(ScreenNavAction::OpenChat(target));
                                }
                                ui.add_space(4.0);
                            }

                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("ЧАТЫ И СООБЩЕНИЯ")
                                    .size(10.5)
                                    .strong()
                                    .color(theme.text_muted),
                            );
                            ui.add_space(4.0);
                            for chat in &dm.chats().chats {
                                if !q.is_empty()
                                    && !chat.title.to_lowercase().contains(&q)
                                    && !chat.preview_text.to_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                let resp = Frame::new()
                                    .fill(theme.bg_card)
                                    .stroke(Stroke::new(1.0, theme.border_subtle))
                                    .corner_radius(theme.radius)
                                    .inner_margin(Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new(&chat.title)
                                                .strong()
                                                .size(12.5)
                                                .color(theme.text_highlight),
                                        );
                                        ui.label(
                                            RichText::new(&chat.preview_text)
                                                .size(11.5)
                                                .color(theme.text_muted),
                                        );
                                    })
                                    .response
                                    .interact(Sense::click());
                                if resp.clicked() {
                                    *open = false;
                                    nav = Some(ScreenNavAction::OpenChat(chat.id));
                                }
                                ui.add_space(4.0);
                            }
                        }
                    }
                });
        });

    nav
}
