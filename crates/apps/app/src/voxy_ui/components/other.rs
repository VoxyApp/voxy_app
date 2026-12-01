use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

use crate::voxy_ui::{VoxyTheme, theme::Palette};

pub(crate) fn voxy_switch(ui: &mut Ui, on: &mut bool) -> Response {
    let theme = VoxyTheme::current(ui);
    let desired_size = Vec2::new(38.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());

    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let painter = ui.painter();
        let radius = rect.height() * 0.5;

        let bg = if *on { theme.accent } else { theme.bg_element };
        painter.rect_filled(rect, radius, bg);
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, theme.border_subtle),
            egui::StrokeKind::Inside,
        );

        let circle_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let center = Pos2::new(circle_x, rect.center().y);
        painter.circle_filled(center, radius - 3.0, theme.text_highlight);
    }

    response
}

pub(crate) fn voxy_option_card(
    ui: &mut Ui,
    selected: bool,
    title: &str,
    subtitle: &str,
    description: &str,
) -> Response {
    let theme = VoxyTheme::current(ui);
    let desired_size = Vec2::new(200.0, 128.0);
    let (rect, response) = ui.allocate_exact_size(desired_size, Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let bg = if selected {
            Palette::GREEN_ALPHA_15
        } else {
            theme.bg_card
        };
        let border = if selected {
            Stroke::new(1.5, theme.accent)
        } else if response.hovered() {
            Stroke::new(1.0, theme.border_default)
        } else {
            Stroke::new(1.0, theme.border_subtle)
        };

        painter.rect_filled(rect, theme.radius, bg);
        painter.rect_stroke(rect, theme.radius, border, egui::StrokeKind::Inside);

        // Чекбокс в правом верхнем углу
        let cb_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 28.0, rect.top() + 12.0),
            Vec2::splat(16.0),
        );
        if selected {
            painter.rect_filled(cb_rect, 4.0, theme.accent);
            painter.text(
                cb_rect.center(),
                Align2::CENTER_CENTER,
                "✓",
                FontId::proportional(11.0),
                theme.text_highlight,
            );
        } else {
            painter.rect_stroke(
                cb_rect,
                4.0,
                Stroke::new(1.0, theme.border_default),
                egui::StrokeKind::Inside,
            );
        }

        // Текстовый блок
        let x = rect.left() + 14.0;
        painter.text(
            Pos2::new(x, rect.top() + 56.0),
            Align2::LEFT_TOP,
            title,
            FontId::proportional(14.0),
            theme.text_highlight,
        );
        painter.text(
            Pos2::new(x, rect.top() + 76.0),
            Align2::LEFT_TOP,
            subtitle,
            FontId::proportional(12.0),
            theme.accent,
        );
        painter.text(
            Pos2::new(x, rect.top() + 96.0),
            Align2::LEFT_TOP,
            description,
            FontId::proportional(11.0),
            theme.text_muted,
        );
    }

    response
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PresenceStatus {
    Speaking,
    Online,
    Muted,
    Away,
    Offline,
}

pub(crate) fn voxy_presence_avatar(
    ui: &mut Ui,
    initials: &str,
    size: f32,
    status: PresenceStatus,
) -> Response {
    let theme = VoxyTheme::current(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let center = rect.center();
        let radius = size * 0.5;

        // Кольцо Speaking
        if status == PresenceStatus::Speaking {
            painter.circle_stroke(center, radius + 2.5, Stroke::new(2.0, theme.status_online));
        }

        // Круг аватара
        painter.circle_filled(center, radius, theme.bg_avatar);
        painter.circle_stroke(center, radius, Stroke::new(1.0, theme.border_subtle));

        painter.text(
            center,
            Align2::CENTER_CENTER,
            initials,
            FontId::proportional(size * 0.38),
            theme.text_primary,
        );

        // Индикатор статуса в правом нижнем углу
        let dot_color = match status {
            PresenceStatus::Speaking | PresenceStatus::Online => Some(theme.status_online),
            PresenceStatus::Muted => Some(theme.danger),
            PresenceStatus::Away => Some(theme.warning),
            PresenceStatus::Offline => None,
        };

        if let Some(color) = dot_color {
            let dot_r = (size * 0.16).max(4.0);
            let dot_pos = center + Vec2::splat(radius * 0.707);
            painter.circle_filled(dot_pos, dot_r + 1.5, theme.bg_canvas);
            painter.circle_filled(dot_pos, dot_r, color);
        }
    }

    response
}

/// Role Pill (OWNER, ADMIN, MOD, GUEST, BOT)
pub(crate) fn voxy_role_pill(ui: &mut Ui, role: &str, color: Color32) -> Response {
    let bg = color.linear_multiply(0.2);
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, color.linear_multiply(0.5)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(role).size(10.0).strong().color(color));
        })
        .response
}
