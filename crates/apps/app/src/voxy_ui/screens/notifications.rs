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

pub fn show_notifications_screen(ui: &mut Ui, dm: &mut DataManager) -> Option<ScreenNavAction> {
    voxy_common::alloc_scope!("screen::notifications");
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
