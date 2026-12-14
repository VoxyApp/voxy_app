use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::components::{PresenceStatus, voxy_presence_avatar};
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use std::fmt::Write;
use voxy_common::str::StackStr;

pub(crate) fn voxy_unread_badge(ui: &mut Ui, count: u32, muted: bool) -> Response {
    let theme = VoxyTheme::current(ui);
    let mut label_buf = StackStr::<12>::new();
    let label = if count > 99 {
        "99+"
    } else {
        let _ = write!(label_buf, "{count}");
        label_buf.as_str()
    };
    let w = (18.0 + (label.len().saturating_sub(1) as f32) * 5.0).max(18.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::hover());

    if ui.is_rect_visible(rect) {
        let bg = if muted {
            theme.bg_element
        } else {
            theme.accent
        };
        let fg = if muted {
            theme.text_muted
        } else {
            theme.text_highlight
        };
        ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(10.5),
            fg,
        );
    }
    resp
}

pub(crate) fn voxy_status_tag(ui: &mut Ui, text: &str, color: Color32) -> Response {
    Frame::new()
        .fill(color.linear_multiply(0.18))
        .stroke(Stroke::new(1.0, color.linear_multiply(0.45)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(10.0).strong().color(color));
        })
        .response
}

pub(crate) fn voxy_avatar_group(
    ui: &mut Ui,
    members: &[(&str, PresenceStatus)],
    size: f32,
    max_visible: usize,
) {
    let theme = VoxyTheme::current(ui);
    let visible = members.len().min(max_visible);
    let overflow = members.len().saturating_sub(max_visible);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = -(size * 0.28);
        for &(initials, status) in &members[..visible] {
            voxy_presence_avatar(ui, initials, size, status);
        }
        if overflow > 0 {
            let (_, rect) = ui.allocate_space(Vec2::splat(size));
            let painter = ui.painter();
            let c = rect.center();
            let r = size * 0.5;
            painter.circle_filled(c, r, theme.bg_element);
            painter.circle_stroke(c, r, Stroke::new(1.5, theme.bg_canvas));
            let mut ov_buf = StackStr::<12>::new();
            let _ = write!(ov_buf, "+{overflow}");
            painter.text(
                c,
                Align2::CENTER_CENTER,
                ov_buf.as_str(),
                FontId::proportional(size * 0.34),
                theme.text_primary,
            );
        }
    });
}

pub(crate) fn voxy_tree_item(
    ui: &mut Ui,
    depth: usize,
    expanded: Option<bool>,
    icon: VoxyIcon,
    label: &str,
    selected: bool,
    badge: Option<u32>,
) -> Response {
    let theme = VoxyTheme::current(ui);
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, CornerRadius::same(6), Palette::GREEN_ALPHA_15);
            painter.rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0, Palette::GREEN_ALPHA_35),
                StrokeKind::Inside,
            );
        } else if resp.hovered() {
            painter.rect_filled(rect, CornerRadius::same(6), Palette::WHITE_ALPHA_03);
        }

        let mut x = rect.left() + 8.0 + (depth as f32) * 14.0;
        let cy = rect.center().y;

        if let Some(is_open) = expanded {
            painter.text(
                Pos2::new(x, cy),
                Align2::LEFT_CENTER,
                if is_open { "v" } else { ">" },
                FontId::monospace(11.0),
                theme.text_muted,
            );
        }
        x += 12.0;

        let icon_rect = Rect::from_min_size(Pos2::new(x, cy - 7.0), Vec2::splat(14.0));
        paint_icon(
            painter,
            icon_rect,
            icon,
            if selected {
                theme.accent
            } else {
                theme.text_muted
            },
        );
        x += 20.0;

        painter.text(
            Pos2::new(x, cy),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            if selected {
                theme.text_highlight
            } else {
                theme.text_primary
            },
        );

        if let Some(count) = badge
            && count > 0
        {
            let b_rect =
                Rect::from_center_size(Pos2::new(rect.right() - 16.0, cy), Vec2::new(18.0, 16.0));
            let mut cnt_buf = StackStr::<12>::new();
            let _ = write!(cnt_buf, "{count}");
            painter.rect_filled(b_rect, CornerRadius::same(8), theme.accent);
            painter.text(
                b_rect.center(),
                Align2::CENTER_CENTER,
                cnt_buf.as_str(),
                FontId::proportional(10.0),
                theme.text_highlight,
            );
        }
    }

    resp
}
