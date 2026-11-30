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

pub fn show_login_screen(ui: &mut Ui, dm: &mut DataManager) -> Option<ScreenNavAction> {
    let theme = VoxyTheme::current(ui);
    let mut nav = None;

    ScrollArea::vertical()
        .id_salt(ui.id().with("login_scroll"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                Frame::new()
                    .fill(theme.bg_surface)
                    .stroke(Stroke::new(1.0, theme.border_subtle))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_max_width(400.0);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.label(
                                RichText::new("Вход")
                                    .strong()
                                    .size(22.0)
                                    .color(theme.text_highlight),
                            );
                            ui.label(
                                RichText::new("Добро пожаловать обратно в VOXY")
                                    .size(12.5)
                                    .color(theme.text_muted),
                            );
                            ui.add_space(16.0);

                            VoxyTextInput::new(&mut dm.auth().auth.login_email)
                                .label("Email или Имя пользователя")
                                .placeholder("alex.design")
                                .show(ui);
                            ui.add_space(10.0);

                            VoxyTextInput::new(&mut dm.auth().auth.login_password)
                                .label("Пароль")
                                .password()
                                .show(ui);

                            if let Some(err) = &dm.auth().auth.login_error {
                                ui.add_space(6.0);
                                ui.label(RichText::new(err).size(11.5).color(theme.danger));
                            }

                            ui.add_space(16.0);
                            if ui
                                .add(VoxyButton::new("Войти").primary().full_width(ui))
                                .clicked()
                            {
                                if dm.auth().try_login() {
                                    nav = Some(ScreenNavAction::OpenScreen(AppScreen::TwoFactor));
                                }
                            }

                            ui.add_space(16.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Ещё нет аккаунта?")
                                        .size(12.0)
                                        .color(theme.text_muted),
                                );
                                if ui
                                    .add(VoxyButton::new("Регистрация").ghost().small())
                                    .clicked()
                                {
                                    nav = Some(ScreenNavAction::OpenScreen(AppScreen::Register));
                                }
                            });
                        });
                    });
            });
        });

    nav
}

/// Экран ввода двухфакторного кода (TOTP) — 6 квадратиков с крупными цифрами
pub fn show_two_factor_screen(ui: &mut Ui, dm: &mut DataManager) -> Option<ScreenNavAction> {
    let theme = VoxyTheme::current(ui);
    let mut nav = None;

    ScrollArea::vertical()
        .id_salt(ui.id().with("totp_scroll"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(28.0);
            ui.vertical_centered(|ui| {
                Frame::new()
                    .fill(theme.bg_surface)
                    .stroke(Stroke::new(1.0, theme.border_subtle))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Двухфакторный код")
                                        .strong()
                                        .size(20.0)
                                        .color(theme.text_highlight),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    voxy_status_tag(ui, "TOTP", theme.accent);
                                });
                            });
                            ui.label(
                                RichText::new(
                                    "Введите 6-значный код из приложения аутентификатора",
                                )
                                .size(12.5)
                                .color(theme.text_muted),
                            );
                            ui.add_space(18.0);

                            let (typed_digits, backspace_pressed) = ui.input(|i| {
                                let digits: Vec<char> = i
                                    .events
                                    .iter()
                                    .filter_map(|ev| match ev {
                                        egui::Event::Text(s) => Some(s.chars().collect::<Vec<_>>()),
                                        _ => None,
                                    })
                                    .flatten()
                                    .filter(|c| c.is_ascii_digit())
                                    .collect();
                                let bs = i.key_pressed(egui::Key::Backspace);
                                (digits, bs)
                            });

                            let mut cur_digits: Vec<char> = dm
                                .auth()
                                .auth
                                .totp_code
                                .chars()
                                .filter(|c| c.is_ascii_digit())
                                .take(6)
                                .collect();

                            for d in typed_digits {
                                if cur_digits.len() < 6 {
                                    cur_digits.push(d);
                                }
                            }
                            if backspace_pressed && !cur_digits.is_empty() {
                                cur_digits.pop();
                            }
                            dm.auth().auth.totp_code = cur_digits.iter().collect();

                            let mut cells = [' '; 6];
                            for (i, c) in dm
                                .auth()
                                .auth
                                .totp_code
                                .chars()
                                .filter(|ch| ch.is_ascii_digit())
                                .take(6)
                                .enumerate()
                            {
                                cells[i] = c;
                            }
                            let active_cell = cells.iter().position(|&c| c == ' ').unwrap_or(5);

                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                for idx in 0..6 {
                                    let ch = cells[idx];
                                    let is_active = idx == active_cell;
                                    let (box_rect, box_resp) =
                                        ui.allocate_exact_size(Vec2::splat(52.0), Sense::click());
                                    if box_resp.clicked() {
                                        ui.memory_mut(|m| m.request_focus(box_resp.id));
                                    }
                                    if ui.is_rect_visible(box_rect) {
                                        let p = ui.painter();
                                        let bg = if ch != ' ' {
                                            theme.bg_card
                                        } else if is_active {
                                            theme.bg_element
                                        } else {
                                            theme.bg_canvas
                                        };
                                        let stroke = if is_active || box_resp.hovered() {
                                            Stroke::new(2.0, theme.accent)
                                        } else if ch != ' ' {
                                            Stroke::new(1.2, theme.border_default)
                                        } else {
                                            Stroke::new(1.0, theme.border_subtle)
                                        };
                                        p.rect_filled(box_rect, CornerRadius::same(10), bg);
                                        p.rect_stroke(
                                            box_rect,
                                            CornerRadius::same(10),
                                            stroke,
                                            StrokeKind::Inside,
                                        );
                                        if ch != ' ' {
                                            p.text(
                                                box_rect.center(),
                                                Align2::CENTER_CENTER,
                                                ch.to_string(),
                                                FontId::proportional(24.0),
                                                theme.text_highlight,
                                            );
                                        } else if is_active {
                                            p.line_segment(
                                                [
                                                    box_rect.center() - Vec2::new(0.0, 11.0),
                                                    box_rect.center() + Vec2::new(0.0, 11.0),
                                                ],
                                                Stroke::new(1.5, theme.accent_light),
                                            );
                                        }
                                    }
                                }
                            });

                            if let Some(err) = &dm.auth().auth.totp_error {
                                ui.add_space(8.0);
                                ui.label(RichText::new(err).size(11.5).color(theme.danger));
                            }

                            ui.add_space(18.0);
                            if ui
                                .add(VoxyButton::new("Подтвердить").primary().full_width(ui))
                                .clicked()
                            {
                                if dm.auth().try_verify_totp() {
                                    nav = Some(ScreenNavAction::OpenScreen(AppScreen::Loading));
                                }
                            }

                            ui.add_space(12.0);
                            if ui
                                .add(VoxyButton::new("< Назад ко входу").ghost().small())
                                .clicked()
                            {
                                nav = Some(ScreenNavAction::OpenScreen(AppScreen::Login));
                            }
                        });
                    });
            });
        });

    nav
}

pub fn show_register_screen(ui: &mut Ui, dm: &mut DataManager) -> Option<ScreenNavAction> {
    let theme = VoxyTheme::current(ui);
    let mut nav = None;

    ScrollArea::vertical()
        .id_salt(ui.id().with("register_scroll"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                Frame::new()
                    .fill(theme.bg_surface)
                    .stroke(Stroke::new(1.0, theme.border_subtle))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_max_width(400.0);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.label(
                                RichText::new("Регистрация")
                                    .strong()
                                    .size(22.0)
                                    .color(theme.text_highlight),
                            );
                            ui.label(
                                RichText::new("Создайте учётную запись")
                                    .size(12.5)
                                    .color(theme.text_muted),
                            );
                            ui.add_space(14.0);

                            VoxyTextInput::new(&mut dm.auth().auth.reg_full_name)
                                .label("Имя и Фамилия")
                                .placeholder("Алексей Смирнов")
                                .show(ui);
                            ui.add_space(8.0);

                            VoxyTextInput::new(&mut dm.auth().auth.reg_username)
                                .label("Username")
                                .placeholder("@alex_dev")
                                .show(ui);
                            ui.add_space(8.0);

                            VoxyTextInput::new(&mut dm.auth().auth.reg_password)
                                .label("Пароль")
                                .password()
                                .show(ui);

                            ui.add_space(10.0);
                            voxy_checkbox(
                                ui,
                                &mut dm.auth().auth.reg_accept_terms,
                                "Принимаю условия сервиса",
                            );

                            if let Some(err) = &dm.auth().auth.reg_error {
                                ui.add_space(6.0);
                                ui.label(RichText::new(err).size(11.5).color(theme.danger));
                            }

                            ui.add_space(14.0);
                            if ui
                                .add(VoxyButton::new("Продолжить").primary().full_width(ui))
                                .clicked()
                            {
                                if dm.auth().try_register() {
                                    nav = Some(ScreenNavAction::OpenScreen(AppScreen::Loading));
                                }
                            }

                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Уже есть аккаунт?")
                                        .size(12.0)
                                        .color(theme.text_muted),
                                );
                                if ui.add(VoxyButton::new("Войти").ghost().small()).clicked() {
                                    nav = Some(ScreenNavAction::OpenScreen(AppScreen::Login));
                                }
                            });
                        });
                    });
            });
        });

    nav
}

/// Плавный экран загрузки без дёрганий при переключении статусов
pub fn show_loading_screen(ui: &mut Ui, dm: &mut DataManager) -> Option<ScreenNavAction> {
    let theme = VoxyTheme::current(ui);

    let (dt, t) = ui.input(|i| (i.unstable_dt.clamp(0.004, 0.032), i.time as f32));
    dm.auth().auth.loading_progress = (dm.auth().auth.loading_progress + dt * 0.30).min(1.0);

    let stages = [
        "Проверка учётной записи...",
        "Загрузка списка диалогов...",
        "Подготовка серверов и каналов...",
        "Синхронизация уведомлений...",
        "Открываем чаты...",
    ];
    let step_idx =
        ((dm.auth().auth.loading_progress * (stages.len() as f32)) as usize).min(stages.len() - 1);
    dm.auth().auth.loading_step = step_idx;
    dm.auth().auth.loading_status = stages[step_idx].to_string();

    if dm.auth().auth.loading_progress >= 1.0 {
        dm.auth().auth.logged_in = true;
        return Some(ScreenNavAction::OpenScreen(AppScreen::Chats));
    }

    let avail_h = ui.available_height();
    let top_offset = ((avail_h - 320.0) * 0.45).max(32.0);

    ui.vertical_centered(|ui| {
        ui.add_space(top_offset);
        Frame::new()
            .fill(theme.bg_surface)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(18))
            .inner_margin(Margin::symmetric(36, 32))
            .show(ui, |ui| {
                ui.set_max_width(420.0);
                ui.vertical_centered(|ui| {
                    let (anim_rect, _) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::hover());
                    {
                        let p = ui.painter();
                        let c = anim_rect.center();
                        let breath = 40.0 + 2.5 * (t * 2.4).sin();
                        p.circle_stroke(c, breath, Stroke::new(1.2, Palette::GREEN_ALPHA_20));

                        for k in 0..6 {
                            let angle = t * 2.2 + (k as f32) * (std::f32::consts::TAU / 6.0);
                            let dot_pos = c + Vec2::new(angle.cos() * 36.0, angle.sin() * 36.0);
                            let alpha = 0.35 + 0.65 * ((k as f32 + 1.0) / 6.0);
                            p.circle_filled(dot_pos, 3.0, theme.accent.linear_multiply(alpha));
                        }

                        let core_rect = Rect::from_center_size(c, Vec2::splat(52.0));
                        p.rect_filled(core_rect, CornerRadius::same(15), theme.bg_card);
                        p.rect_stroke(
                            core_rect,
                            CornerRadius::same(15),
                            Stroke::new(1.5, theme.accent),
                            StrokeKind::Inside,
                        );
                        paint_icon(
                            p,
                            core_rect.shrink(14.0),
                            VoxyIcon::Chat,
                            theme.accent_light,
                        );
                    }

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("VOXY")
                            .strong()
                            .size(23.0)
                            .color(theme.text_highlight),
                    );
                    ui.add_space(12.0);

                    let bar_w = 290.0;
                    let (bar_rect, _) =
                        ui.allocate_exact_size(Vec2::new(bar_w, 6.0), Sense::hover());
                    {
                        let p = ui.painter();
                        p.rect_filled(bar_rect, CornerRadius::same(3), theme.bg_element);
                        let fill_w =
                            bar_rect.width() * dm.auth().auth.loading_progress.clamp(0.04, 1.0);
                        let fill_rect =
                            Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
                        p.rect_filled(fill_rect, CornerRadius::same(3), theme.accent);
                    }

                    ui.add_space(12.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(320.0, 22.0),
                        Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            ui.label(
                                RichText::new(&dm.auth().auth.loading_status)
                                    .size(13.0)
                                    .color(theme.text_primary),
                            );
                        },
                    );
                });
            });
    });

    None
}

/// Встроенный / панельный контекстный поиск (без вызова Area изнутри вложенных панелей)
pub fn show_search_overlay_drawer(
    ui: &mut Ui,
    dm: &mut DataManager,
    open: &mut bool,
) -> Option<ScreenNavAction> {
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

pub fn show_notifications_screen(ui: &mut Ui, dm: &mut DataManager) -> Option<ScreenNavAction> {
    let theme = VoxyTheme::current(ui);
    let mut nav = None;

    ScrollArea::vertical()
        .id_salt(ui.id().with("notifications_scroll"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Уведомления")
                        .strong()
                        .size(20.0)
                        .color(theme.text_highlight),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(VoxyButton::new("Прочитать все").ghost().small())
                        .clicked()
                    {
                        dm.ui().mark_all_notifications_read();
                    }
                });
            });
            ui.separator();
            ui.add_space(6.0);

            for idx in 0..dm.ui().notifications.len() {
                let n = dm.ui().notifications[idx].clone();
                let row_resp = Frame::new()
                    .fill(if n.unread {
                        theme.bg_card
                    } else {
                        theme.bg_surface
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if n.unread {
                            Palette::GREEN_ALPHA_35
                        } else {
                            theme.border_subtle
                        },
                    ))
                    .corner_radius(theme.radius)
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            voxy_presence_avatar(
                                ui,
                                &n.initials,
                                34.0,
                                if n.is_system {
                                    PresenceStatus::Online
                                } else {
                                    PresenceStatus::Speaking
                                },
                            );
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(&n.title)
                                        .strong()
                                        .size(13.0)
                                        .color(theme.text_highlight),
                                );
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    ui.label(
                                        RichText::new(&n.body).size(12.0).color(theme.text_muted),
                                    );
                                    if let Some(mention) = &n.mention_user {
                                        ui.label(
                                            RichText::new(mention)
                                                .strong()
                                                .size(12.0)
                                                .color(theme.accent_light),
                                        );
                                    }
                                    if let Some(chat_tag) = &n.chat_tag {
                                        ui.label(
                                            RichText::new(format!("в {chat_tag}"))
                                                .strong()
                                                .size(12.0)
                                                .color(theme.accent),
                                        );
                                    }
                                });
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(&n.time_ago)
                                        .size(11.0)
                                        .color(theme.text_muted),
                                );
                            });
                        });
                    })
                    .response
                    .interact(Sense::click());

                if row_resp.clicked() {
                    dm.ui().notifications[idx].unread = false;
                    if let Some(cid) = n.chat_id {
                        nav = Some(ScreenNavAction::OpenChat(cid));
                    } else {
                        nav = Some(ScreenNavAction::OpenScreen(AppScreen::Chats));
                    }
                }
                ui.add_space(6.0);
            }
        });

    nav
}

pub fn show_profile_screen(ui: &mut Ui, dm: &mut DataManager) -> Option<ScreenNavAction> {
    let theme = VoxyTheme::current(ui);
    let mut nav = None;

    ScrollArea::vertical()
        .id_salt(ui.id().with("profile_scroll"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new()
                .fill(theme.bg_card)
                .stroke(Stroke::new(1.0, theme.border_subtle))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let auth = dm.auth();
                        voxy_presence_avatar(
                            ui,
                            &auth.profile.initials,
                            64.0,
                            if auth.profile.online {
                                PresenceStatus::Online
                            } else {
                                PresenceStatus::Offline
                            },
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(&auth.profile.full_name)
                                .strong()
                                .size(18.0)
                                .color(theme.text_highlight),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} • {}",
                                auth.profile.username, auth.profile.role
                            ))
                            .size(12.0)
                            .color(theme.accent_light),
                        );
                    });
                });

            ui.add_space(12.0);
            Frame::new()
                .fill(theme.bg_card)
                .stroke(Stroke::new(1.0, theme.border_subtle))
                .corner_radius(theme.radius)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Уведомления и звуки").size(13.0));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            voxy_switch(ui, &mut dm.auth().profile.notifications_enabled);
                        });
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Аппаратное ускорение").size(13.0));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            voxy_switch(ui, &mut dm.auth().profile.hw_accel);
                        });
                    });
                });

            ui.add_space(10.0);
            Frame::new()
                .fill(theme.bg_card)
                .stroke(Stroke::new(1.0, theme.border_subtle))
                .corner_radius(theme.radius)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Качество аудио (Opus)").size(13.0));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            voxy_status_tag(
                                ui,
                                &format!("{} kbps", dm.auth().profile.audio_quality_kbps),
                                theme.accent,
                            );
                        });
                    });
                    ui.add_space(6.0);
                    let mut q_pct = ((dm.auth().profile.audio_quality_kbps as f32 / 256.0) * 100.0)
                        .clamp(10.0, 100.0);
                    if ui
                        .add(VoxyPillSlider::new(&mut q_pct, 10.0..=100.0, "Битрейт"))
                        .changed()
                    {
                        dm.auth().profile.audio_quality_kbps =
                            ((q_pct / 100.0) * 256.0).round() as u32;
                    }
                });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui
                    .add(VoxyButton::new("Расширенные настройки").primary())
                    .clicked()
                {
                    nav = Some(ScreenNavAction::OpenPreferences);
                }
                if ui
                    .add(VoxyButton::new("Выйти из аккаунта").danger())
                    .clicked()
                {
                    dm.logout();
                    nav = Some(ScreenNavAction::OpenScreen(AppScreen::Login));
                }
            });
        });

    nav
}

pub fn show_group_profile_screen(
    ui: &mut Ui,
    dm: &mut DataManager,
    chat_id: u64,
) -> Option<ScreenNavAction> {
    let theme = VoxyTheme::current(ui);
    let mut nav = None;

    let Some(chat) = dm.chats().chats.iter().find(|c| c.id == chat_id).cloned() else {
        ui.label("Групповой чат не найден");
        return None;
    };

    ScrollArea::vertical()
        .id_salt(ui.id().with(("group_profile_scroll", chat_id)))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.add(VoxyButton::new("< Назад в чат").small()).clicked() {
                    nav = Some(ScreenNavAction::OpenChat(chat_id));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(VoxyButton::new("Позвонить группе").primary().small())
                        .clicked()
                    {
                        nav = Some(ScreenNavAction::StartCall {
                            chat_id,
                            title: chat.title.clone(),
                        });
                    }
                });
            });

            ui.add_space(10.0);
            Frame::new()
                .fill(theme.bg_card)
                .stroke(Stroke::new(1.0, theme.border_subtle))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let init = chat.initials.clone().unwrap_or_else(|| "ГР".into());
                        voxy_presence_avatar(ui, &init, 60.0, PresenceStatus::Online);
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(&chat.title)
                                .strong()
                                .size(18.0)
                                .color(theme.text_highlight),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Групповой чат • {} участников",
                                chat.members.len()
                            ))
                            .size(12.0)
                            .color(theme.text_muted),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(&chat.description)
                                .size(12.5)
                                .color(theme.text_primary),
                        );
                    });
                });

            ui.add_space(12.0);
            ui.label(
                RichText::new("УЧАСТНИКИ ГРУППЫ")
                    .size(10.5)
                    .strong()
                    .color(theme.text_muted),
            );
            ui.add_space(6.0);

            for member in &chat.members {
                Frame::new()
                    .fill(theme.bg_card)
                    .stroke(Stroke::new(1.0, theme.border_subtle))
                    .corner_radius(theme.radius)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            voxy_presence_avatar(
                                ui,
                                &member.initials,
                                32.0,
                                if member.online {
                                    PresenceStatus::Online
                                } else {
                                    PresenceStatus::Offline
                                },
                            );
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(&member.name)
                                        .strong()
                                        .size(13.0)
                                        .color(theme.text_highlight),
                                );
                                ui.label(
                                    RichText::new(&member.username)
                                        .size(11.5)
                                        .color(theme.accent_light),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                voxy_status_tag(ui, &member.role, theme.accent_muted);
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        });

    nav
}
