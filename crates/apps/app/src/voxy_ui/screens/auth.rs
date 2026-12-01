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
