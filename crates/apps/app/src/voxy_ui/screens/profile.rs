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

pub fn show_profile_screen(ui: &mut Ui, dm: &mut DataManager) -> Option<ScreenNavAction> {
    voxy_common::alloc_scope!("screen::profile");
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
