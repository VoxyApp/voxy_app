use crate::voxy_ui::components::VoxyButton;
use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use egui::{CornerRadius, Frame, Margin, Pos2, Rect, Sense, Stroke, Ui, Vec2};

pub(crate) enum CallBannerAction {
    ToggleMic,
    ToggleCamera,
    ToggleScreen,
    Disconnect,
}

fn icon_action_button(
    ui: &mut Ui,
    icon: VoxyIcon,
    active: bool,
    danger: bool,
) -> bool {
    let theme = VoxyTheme::current(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let bg = if danger {
        if resp.hovered() {
            egui::Color32::from_rgb(0xdf, 0x6c, 0x6c)
        } else {
            theme.danger
        }
    } else if active {
        if resp.hovered() {
            egui::Color32::from_rgb(0x42, 0xb5, 0x77)
        } else {
            theme.accent
        }
    } else if resp.hovered() {
        theme.bg_hover
    } else {
        theme.bg_element
    };

    let fg = if danger || active || resp.hovered() {
        theme.text_highlight
    } else {
        theme.text_primary
    };

    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    paint_icon(ui.painter(), rect.shrink(6.0), icon, fg);
    resp.clicked()
}

pub(crate) fn voxy_call_banner(
    ui: &mut Ui,
    channel_name: &str,
    duration: &str,
    mic_muted: bool,
    cam_on: bool,
    screen_on: bool,
) -> Option<CallBannerAction> {
    let theme = VoxyTheme::current(ui);
    let mut action = None;

    Frame::new()
        .fill(theme.bg_banner)
        .stroke(Stroke::new(1.0, Palette::GREEN_ALPHA_35))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().circle_filled(dot_r.center(), 4.0, theme.status_online);

                ui.label(
                    egui::RichText::new(channel_name)
                        .strong()
                        .size(13.0)
                        .color(theme.text_highlight),
                );
                ui.label(
                    egui::RichText::new(duration)
                        .monospace()
                        .size(12.0)
                        .color(theme.accent_light),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_action_button(ui, VoxyIcon::PhoneOff, false, true) {
                        action = Some(CallBannerAction::Disconnect);
                    }
                    if icon_action_button(ui, VoxyIcon::Screen, screen_on, false) {
                        action = Some(CallBannerAction::ToggleScreen);
                    }
                    if icon_action_button(ui, VoxyIcon::Camera, cam_on, false) {
                        action = Some(CallBannerAction::ToggleCamera);
                    }
                    let mic_ic = if mic_muted { VoxyIcon::MicOff } else { VoxyIcon::Mic };
                    if icon_action_button(ui, mic_ic, false, mic_muted) {
                        action = Some(CallBannerAction::ToggleMic);
                    }
                });
            });
        });

    action
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Info,
    Success,
    Warning,
    Danger,
}

pub(crate) fn voxy_toast(
    ui: &mut Ui,
    kind: ToastKind,
    title: &str,
    message: &str,
) -> bool {
    let theme = VoxyTheme::current(ui);
    let accent = match kind {
        ToastKind::Info => theme.info,
        ToastKind::Success => theme.status_online,
        ToastKind::Warning => theme.warning,
        ToastKind::Danger => theme.danger,
    };
    let mut closed = false;

    let resp = Frame::new()
        .fill(theme.bg_card)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(title)
                            .strong()
                            .size(13.0)
                            .color(theme.text_highlight),
                    );
                    ui.label(
                        egui::RichText::new(message)
                            .size(12.0)
                            .color(theme.text_muted),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                    if ui.add(VoxyButton::new("✕").ghost().small()).clicked() {
                        closed = true;
                    }
                });
            });
        })
        .response;

    let bar = Rect::from_min_size(
        Pos2::new(resp.rect.left() + 4.0, resp.rect.top() + 6.0),
        Vec2::new(3.0, (resp.rect.height() - 12.0).max(4.0)),
    );
    ui.painter().rect_filled(bar, CornerRadius::same(2), accent);

    closed
}

pub(crate) fn voxy_empty_state(
    ui: &mut Ui,
    icon: VoxyIcon,
    title: &str,
    subtitle: &str,
    cta_label: Option<&str>,
) -> bool {
    let theme = VoxyTheme::current(ui);
    let mut cta_clicked = false;

    Frame::new()
        .fill(theme.bg_card)
        .stroke(Stroke::new(1.0, theme.border_card))
        .corner_radius(theme.radius)
        .inner_margin(Margin::symmetric(20, 24))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                paint_icon(ui.painter(), ic_r, icon, theme.text_muted);
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(title)
                        .strong()
                        .size(14.0)
                        .color(theme.text_highlight),
                );
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(subtitle)
                        .size(12.0)
                        .color(theme.text_muted),
                );
                if let Some(cta) = cta_label {
                    ui.add_space(10.0);
                    if ui.add(VoxyButton::new(cta).primary()).clicked() {
                        cta_clicked = true;
                    }
                }
            });
        });

    cta_clicked
}
