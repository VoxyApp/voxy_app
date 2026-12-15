use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use std::fmt::Write;
use voxy_common::str::StackStr;

use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::theme::Palette;
use crate::voxy_ui::{ChatPreview, ChatTab, ChatsScreenState, VoxyTheme};
use voxy_common::components::text::label_cache::{
    label_galley, label_galley_truncated, paint_text,
};

pub fn paint_typing_dots(ui: &mut Ui, color: Color32) {
    let t = ui.input(|i| i.time) as f32;
    let (_, rect) = ui.allocate_space(Vec2::new(26.0, 14.0));
    let painter = ui.painter();
    for idx in 0..3 {
        let phase = t * 5.2 - (idx as f32) * 0.75;
        let bounce = phase.sin().max(0.0);
        let alpha = (0.4 + 0.6 * bounce).clamp(0.0, 1.0);
        let x = rect.left() + 4.0 + (idx as f32) * 8.0;
        let y = rect.center().y + 1.5 - bounce * 3.5;
        painter.circle_filled(Pos2::new(x, y), 2.1, color.linear_multiply(alpha));
    }
}

pub fn show_filter_tabs(ui: &mut Ui, state: &mut ChatsScreenState, theme: &VoxyTheme) {
    let tabs = [
        (ChatTab::All, "Все", 4u32),
        (ChatTab::Personal, "Личные", 2u32),
        (ChatTab::Work, "Работа", 2u32),
    ];

    Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            let total_w = ui.available_width();
            let tab_w = (total_w - 8.0) / 3.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (tab, label, count) in tabs {
                    let active = state.active_filter == tab;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(tab_w, 30.0), Sense::click());

                    if resp.clicked() {
                        state.active_filter = tab;
                    }

                    if ui.is_rect_visible(rect) {
                        let painter = ui.painter();
                        if active {
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(10),
                                Palette::GREEN_ALPHA_15,
                            );
                            painter.rect_stroke(
                                rect,
                                CornerRadius::same(10),
                                Stroke::new(1.0, Palette::GREEN_ALPHA_35),
                                StrokeKind::Inside,
                            );
                        } else if resp.hovered() {
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(10),
                                Palette::WHITE_ALPHA_03,
                            );
                        }

                        let text_color = if active {
                            theme.text_highlight
                        } else {
                            theme.text_muted
                        };

                        let badge_w = 18.0;
                        let badge_h = 16.0;
                        let gap = 6.0;

                        let galley =
                            label_galley(painter.ctx(), label, &FontId::proportional(13.0));
                        let content_w = galley.size().x + gap + badge_w;
                        let start_x = rect.center().x - content_w * 0.5;

                        painter.galley(
                            Pos2::new(start_x, rect.center().y - galley.size().y * 0.5),
                            galley,
                            text_color,
                        );

                        let badge_rect = Rect::from_min_size(
                            Pos2::new(
                                start_x + content_w - badge_w,
                                rect.center().y - badge_h * 0.5,
                            ),
                            Vec2::new(badge_w, badge_h),
                        );
                        let badge_bg = if active {
                            theme.accent
                        } else {
                            theme.bg_element
                        };
                        let badge_fg = if active {
                            theme.text_highlight
                        } else {
                            theme.text_muted
                        };

                        let mut cnt_buf = StackStr::<12>::new();
                        let _ = write!(cnt_buf, "{count}");
                        painter.rect_filled(badge_rect, CornerRadius::same(8), badge_bg);
                        paint_text(
                            painter,
                            badge_rect.center(),
                            Align2::CENTER_CENTER,
                            cnt_buf.as_str(),
                            FontId::proportional(10.0),
                            badge_fg,
                        );
                    }
                }
            });
        });
}

pub fn show_chat_row(
    ui: &mut Ui,
    chat: &ChatPreview,
    selected: bool,
    theme: &VoxyTheme,
) -> Response {
    voxy_common::alloc_scope!("chat::row");
    let row_height = 64.0;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_height), Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();

        if selected {
            painter.rect_filled(rect, theme.radius, theme.bg_card);
        } else if response.hovered() {
            painter.rect_filled(rect, theme.radius, Palette::WHITE_ALPHA_03);
        }

        let avatar_size = 44.0;
        let avatar_center = Pos2::new(rect.left() + 4.0 + avatar_size * 0.5, rect.center().y);
        let avatar_r = avatar_size * 0.5;

        painter.circle_filled(avatar_center, avatar_r, theme.bg_avatar);

        if let Some(initials) = &chat.initials {
            paint_text(
                painter,
                avatar_center,
                Align2::CENTER_CENTER,
                initials.as_str(),
                FontId::proportional(15.0),
                theme.text_primary,
            );
        }

        if chat.online {
            let dot_r = 5.0;
            let dot_pos = avatar_center + Vec2::splat(avatar_r * 0.707);
            painter.circle_filled(dot_pos, dot_r + 2.0, theme.bg_canvas);
            painter.circle_filled(dot_pos, dot_r, theme.status_online);
        }

        let right_x = rect.right() - 6.0;
        let top_y = rect.top() + 14.0;
        let bot_y = rect.bottom() - 14.0;

        let time_left_x = if chat.pinned {
            let pill_w = 56.0;
            let pill_h = 20.0;
            let pill_rect = Rect::from_min_size(
                Pos2::new(right_x - pill_w, top_y - 3.0),
                Vec2::new(pill_w, pill_h),
            );
            painter.rect_filled(pill_rect, CornerRadius::same(10), theme.bg_element);
            paint_icon(
                painter,
                Rect::from_center_size(
                    Pos2::new(pill_rect.left() + 11.0, pill_rect.center().y),
                    Vec2::splat(10.0),
                ),
                VoxyIcon::Pin,
                theme.text_muted,
            );
            paint_text(
                painter,
                Pos2::new(pill_rect.right() - 7.0, pill_rect.center().y),
                Align2::RIGHT_CENTER,
                chat.timestamp.as_str(),
                FontId::proportional(11.0),
                theme.text_muted,
            );
            pill_rect.left() - 6.0
        } else {
            let galley = paint_text(
                painter,
                Pos2::new(right_x, top_y + 6.0),
                Align2::RIGHT_CENTER,
                chat.timestamp.as_str(),
                FontId::proportional(11.0),
                theme.text_muted,
            );
            right_x - galley.width() - 6.0
        };

        match chat.receipt {
            crate::voxy_ui::ReadReceipt::Sent => {
                paint_text(
                    painter,
                    Pos2::new(time_left_x, top_y + 6.0),
                    Align2::RIGHT_CENTER,
                    "✓",
                    FontId::proportional(12.0),
                    theme.text_muted,
                );
            }
            crate::voxy_ui::ReadReceipt::Read => {
                paint_text(
                    painter,
                    Pos2::new(time_left_x, top_y + 6.0),
                    Align2::RIGHT_CENTER,
                    "✓✓",
                    FontId::proportional(12.0),
                    theme.accent,
                );
            }
            crate::voxy_ui::ReadReceipt::None => {}
        }

        if chat.unread_count > 0 {
            let badge_r = 9.0;
            let badge_center = Pos2::new(right_x - badge_r, bot_y - 4.0);
            let badge_bg = if chat.muted {
                theme.bg_element
            } else {
                theme.accent
            };
            let badge_fg = if chat.muted {
                theme.text_muted
            } else {
                theme.text_highlight
            };

            let mut cnt_buf = StackStr::<12>::new();
            let _ = write!(cnt_buf, "{}", chat.unread_count);
            painter.circle_filled(badge_center, badge_r, badge_bg);
            paint_text(
                painter,
                badge_center,
                Align2::CENTER_CENTER,
                cnt_buf.as_str(),
                FontId::proportional(11.0),
                badge_fg,
            );
        }

        let text_x = rect.left() + avatar_size + 16.0;
        let title_rect = paint_text(
            painter,
            Pos2::new(text_x, top_y - 1.0),
            Align2::LEFT_TOP,
            chat.title.as_str(),
            FontId::proportional(14.5),
            theme.text_highlight,
        );
        let title_end_x = title_rect.right();

        if chat.muted {
            paint_icon(
                painter,
                Rect::from_center_size(
                    Pos2::new(title_end_x + 12.0, top_y + 7.0),
                    Vec2::splat(12.0),
                ),
                VoxyIcon::SpeakerMute,
                theme.text_muted,
            );
        }

        let now = ui.input(|i| i.time);
        if chat.is_typing_at(now) {
            const TYPING_FRAMES: [&str; 3] = ["печатает.", "печатает..", "печатает..."];
            let idx = ((now * 2.5) as usize) % TYPING_FRAMES.len();
            paint_text(
                painter,
                Pos2::new(text_x, bot_y - 3.0),
                Align2::LEFT_CENTER,
                TYPING_FRAMES[idx],
                FontId::proportional(13.0),
                theme.accent_muted,
            );
        } else {
            let mut cur_x = text_x;
            if let Some(sender) = &chat.sender_prefix {
                let s_rect = paint_text(
                    painter,
                    Pos2::new(text_x, bot_y - 10.0),
                    Align2::LEFT_TOP,
                    sender.as_str(),
                    FontId::proportional(13.0),
                    theme.text_primary,
                );
                cur_x += s_rect.width() + 4.0;
            }

            let max_preview_w = (right_x - 28.0 - cur_x).max(40.0);
            let preview_galley = label_galley_truncated(
                painter.ctx(),
                &chat.preview_text,
                &FontId::proportional(13.0),
                max_preview_w,
            );
            painter.galley(
                Pos2::new(cur_x, bot_y - 10.0),
                preview_galley,
                theme.text_muted,
            );
        }
    }

    response
}

pub fn show_floating_bottom_nav(ui: &mut Ui, state: &mut ChatsScreenState, theme: &VoxyTheme) {
    let items = [
        (
            Some(crate::voxy_ui::BottomNavTab::Chats),
            VoxyIcon::Chat,
            "Чаты",
            Some(8u32),
        ),
        (
            Some(crate::voxy_ui::BottomNavTab::Servers),
            VoxyIcon::Server,
            "Сервера",
            Some(2u32),
        ),
        (None, VoxyIcon::Settings, "Настройки", None),
    ];

    let bar_width = (ui.available_width() - 16.0).min(314.0);
    let offset_x = ((ui.available_width() - bar_width) * 0.5).max(0.0);

    ui.horizontal(|ui| {
        ui.add_space(offset_x);
        Frame::new()
            .fill(theme.bg_surface)
            .stroke(Stroke::new(1.0, theme.border_subtle))
            .corner_radius(CornerRadius::same(18))
            .inner_margin(Margin::same(5))
            .show(ui, |ui| {
                let item_w = (bar_width - 18.0) / 3.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (tab_opt, icon, label, badge) in items {
                        let active = tab_opt.map(|t| state.active_nav == t).unwrap_or(false);
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(item_w, 46.0), Sense::click());

                        if resp.clicked() {
                            if let Some(t) = tab_opt {
                                state.active_nav = t;
                                state.narrow_dialog_open = false;
                            } else {
                                state.open_settings_requested = true;
                            }
                        }

                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            if active {
                                painter.rect_filled(
                                    rect,
                                    CornerRadius::same(13),
                                    Palette::GREEN_ALPHA_15,
                                );
                                painter.rect_stroke(
                                    rect,
                                    CornerRadius::same(13),
                                    Stroke::new(1.0, Palette::GREEN_ALPHA_35),
                                    StrokeKind::Inside,
                                );
                            }

                            let fg = if active {
                                theme.text_highlight
                            } else {
                                theme.text_muted
                            };

                            paint_icon(
                                painter,
                                Rect::from_center_size(
                                    Pos2::new(rect.center().x, rect.top() + 16.0),
                                    Vec2::splat(15.0),
                                ),
                                icon,
                                fg,
                            );

                            paint_text(
                                painter,
                                Pos2::new(rect.center().x, rect.bottom() - 10.0),
                                Align2::CENTER_CENTER,
                                label,
                                FontId::proportional(10.5),
                                fg,
                            );

                            if let Some(count) = badge {
                                let b_pos = Pos2::new(rect.center().x + 14.0, rect.top() + 10.0);
                                let b_bg = if active {
                                    theme.accent
                                } else {
                                    theme.bg_element
                                };
                                let b_fg = if active {
                                    theme.text_highlight
                                } else {
                                    theme.text_muted
                                };

                                let mut cnt_buf = StackStr::<12>::new();
                                let _ = write!(cnt_buf, "{count}");
                                painter.circle_filled(b_pos, 7.5, b_bg);
                                paint_text(
                                    painter,
                                    b_pos,
                                    Align2::CENTER_CENTER,
                                    cnt_buf.as_str(),
                                    FontId::proportional(9.5),
                                    b_fg,
                                );
                            }
                        }
                    }
                });
            });
    });
}
