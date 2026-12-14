use crate::voxy_ui::components::icons::{VoxyIcon, paint_icon};
use crate::voxy_ui::theme::{Palette, VoxyTheme};
use egui::{
    Align2, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    TextEdit, Ui, Vec2,
};
use std::fmt::Write;
use voxy_common::str::StackStr;

pub(crate) struct VoxyTextInput<'a> {
    value: &'a mut String,
    placeholder: &'a str,
    label: Option<&'a str>,
    error: Option<&'a str>,
    leading_icon: Option<VoxyIcon>,
    clearable: bool,
    password: bool,
    width: Option<f32>,
    id_salt: Option<egui::Id>,
}

impl<'a> VoxyTextInput<'a> {
    pub(crate) fn new(value: &'a mut String) -> Self {
        Self {
            value,
            placeholder: "",
            label: None,
            error: None,
            leading_icon: None,
            clearable: false,
            password: false,
            width: None,
            id_salt: None,
        }
    }

    pub(crate) fn placeholder(mut self, text: &'a str) -> Self {
        self.placeholder = text;
        self
    }

    pub(crate) fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    pub(crate) fn error(mut self, error: Option<&'a str>) -> Self {
        self.error = error;
        self
    }

    pub(crate) fn search(mut self) -> Self {
        self.leading_icon = Some(VoxyIcon::Search);
        self.clearable = true;
        self
    }

    pub(crate) fn password(mut self) -> Self {
        self.password = true;
        self
    }

    pub(crate) fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    pub(crate) fn id_salt(mut self, id: impl std::hash::Hash + std::fmt::Debug) -> Self {
        self.id_salt = Some(egui::Id::new(id));
        self
    }

    pub(crate) fn show(self, ui: &mut Ui) -> Response {
        let theme = VoxyTheme::current(ui);
        let mut inner_resp = None;

        ui.vertical(|ui| {
            if let Some(lbl) = self.label {
                ui.label(
                    egui::RichText::new(lbl)
                        .size(12.0)
                        .color(theme.text_primary),
                );
                ui.add_space(4.0);
            }

            let target_w = self.width.unwrap_or_else(|| ui.available_width());
            let has_error = self.error.is_some();

            let frame = Frame::new()
                .fill(theme.bg_element)
                .stroke(Stroke::new(
                    1.0,
                    if has_error {
                        theme.danger
                    } else {
                        theme.border_subtle
                    },
                ))
                .corner_radius(theme.radius)
                .inner_margin(Margin::symmetric(10, 6));

            frame.show(ui, |ui| {
                ui.set_width((target_w - 20.0).max(40.0));
                ui.horizontal(|ui| {
                    if let Some(icon) = self.leading_icon {
                        let (_, ic_rect) = ui.allocate_space(Vec2::splat(15.0));
                        paint_icon(ui.painter(), ic_rect, icon, theme.text_muted);
                    }

                    let clear_w = if self.clearable && !self.value.is_empty() {
                        20.0
                    } else {
                        0.0
                    };
                    let edit_w = (ui.available_width() - clear_w).max(20.0);

                    let mut te = TextEdit::singleline(self.value);
                    if let Some(id) = self.id_salt {
                        te = te.id(id);
                    }
                    let resp = ui.add(
                        te.frame(Frame::NONE)
                            .password(self.password)
                            .hint_text(
                                egui::RichText::new(self.placeholder).color(theme.text_subtle),
                            )
                            .desired_width(edit_w),
                    );

                    if resp.has_focus() && !has_error {
                        ui.painter().rect_stroke(
                            resp.rect.expand2(Vec2::new(10.0, 6.0)),
                            theme.radius,
                            Stroke::new(1.5, theme.accent),
                            StrokeKind::Inside,
                        );
                    }

                    if self.clearable && !self.value.is_empty() {
                        let (c_rect, c_resp) =
                            ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                        paint_icon(
                            ui.painter(),
                            c_rect.shrink(2.0),
                            VoxyIcon::Close,
                            if c_resp.hovered() {
                                theme.text_highlight
                            } else {
                                theme.text_muted
                            },
                        );
                        if c_resp.clicked() {
                            self.value.clear();
                        }
                    }

                    inner_resp = Some(resp);
                });
            });

            if let Some(err) = self.error {
                ui.add_space(3.0);
                ui.label(egui::RichText::new(err).size(11.0).color(theme.danger));
            }
        });

        inner_resp.unwrap()
    }
}

pub(crate) fn voxy_checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    let theme = VoxyTheme::current(ui);
    let box_size = 16.0;
    let galley = if label.is_empty() {
        None
    } else {
        Some(ui.painter().layout_no_wrap(
            label.to_owned(),
            FontId::proportional(13.0),
            theme.text_primary,
        ))
    };
    let text_w = galley.as_ref().map_or(0.0, |g| 8.0 + g.size().x);
    let total_w = box_size + text_w;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(total_w, 22.0), Sense::click());

    if resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let box_rect = Rect::from_min_size(
            Pos2::new(rect.left(), rect.center().y - box_size * 0.5),
            Vec2::splat(box_size),
        );

        if *checked {
            painter.rect_filled(box_rect, CornerRadius::same(4), theme.accent);
            paint_icon(
                painter,
                box_rect.shrink(2.5),
                VoxyIcon::Check,
                theme.text_highlight,
            );
        } else {
            let stroke_col = if resp.hovered() {
                theme.accent
            } else {
                theme.border_default
            };
            painter.rect_filled(box_rect, CornerRadius::same(4), theme.bg_element);
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(4),
                Stroke::new(1.0, stroke_col),
                StrokeKind::Inside,
            );
        }

        if let Some(galley) = galley {
            painter.galley(
                Pos2::new(
                    box_rect.right() + 8.0,
                    rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                theme.text_primary,
            );
        }
    }

    resp
}

pub(crate) fn voxy_radio(ui: &mut Ui, selected: bool, label: &str) -> Response {
    let theme = VoxyTheme::current(ui);
    let r = 8.0;
    let galley = if label.is_empty() {
        None
    } else {
        Some(ui.painter().layout_no_wrap(
            label.to_owned(),
            FontId::proportional(13.0),
            theme.text_primary,
        ))
    };
    let text_w = galley.as_ref().map_or(0.0, |g| 8.0 + g.size().x);
    let total_w = r * 2.0 + text_w;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, 22.0), Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let center = Pos2::new(rect.left() + r, rect.center().y);
        painter.circle_filled(center, r, theme.bg_element);
        painter.circle_stroke(
            center,
            r,
            Stroke::new(
                1.5,
                if selected {
                    theme.accent
                } else if resp.hovered() {
                    theme.border_default
                } else {
                    theme.border_subtle
                },
            ),
        );
        if selected {
            painter.circle_filled(center, 4.0, theme.accent);
        }
        if let Some(galley) = galley {
            painter.galley(
                Pos2::new(center.x + r + 8.0, rect.center().y - galley.size().y * 0.5),
                galley,
                theme.text_primary,
            );
        }
    }

    resp
}

pub(crate) fn voxy_segmented_tabs<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str, Option<usize>)],
) -> bool {
    let theme = VoxyTheme::current(ui);
    let mut changed = false;

    Frame::new()
        .fill(theme.bg_surface)
        .stroke(Stroke::new(1.0, theme.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for &(val, label, count) in items {
                    let active = *current == val;
                    let fg = if active {
                        theme.text_highlight
                    } else {
                        theme.text_muted
                    };
                    let galley = ui.painter().layout_no_wrap(
                        label.to_owned(),
                        FontId::proportional(12.5),
                        fg,
                    );
                    let badge_w = if count.is_some() { 22.0 } else { 0.0 };
                    let w = galley.size().x + 20.0 + badge_w;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());

                    if resp.clicked() && !active {
                        *current = val;
                        changed = true;
                    }

                    if ui.is_rect_visible(rect) {
                        let painter = ui.painter();
                        if active {
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(7),
                                Palette::GREEN_ALPHA_15,
                            );
                            painter.rect_stroke(
                                rect,
                                CornerRadius::same(7),
                                Stroke::new(1.0, Palette::GREEN_ALPHA_35),
                                StrokeKind::Inside,
                            );
                        } else if resp.hovered() {
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(7),
                                Palette::WHITE_ALPHA_03,
                            );
                        }

                        let text_x = rect.left() + 10.0;
                        painter.galley(
                            Pos2::new(text_x, rect.center().y - galley.size().y * 0.5),
                            galley,
                            fg,
                        );

                        if let Some(n) = count {
                            let b_rect = Rect::from_min_size(
                                Pos2::new(rect.right() - 22.0, rect.center().y - 7.5),
                                Vec2::new(16.0, 15.0),
                            );
                            painter.rect_filled(
                                b_rect,
                                CornerRadius::same(7),
                                if active {
                                    theme.accent
                                } else {
                                    theme.bg_element
                                },
                            );
                            let mut cnt_buf = StackStr::<12>::new();
                            let _ = write!(cnt_buf, "{n}");
                            painter.text(
                                b_rect.center(),
                                Align2::CENTER_CENTER,
                                cnt_buf.as_str(),
                                FontId::proportional(9.5),
                                if active {
                                    theme.text_highlight
                                } else {
                                    theme.text_muted
                                },
                            );
                        }
                    }
                }
            });
        });

    changed
}

pub(crate) fn voxy_kbd(ui: &mut Ui, shortcut: &str) -> Response {
    let theme = VoxyTheme::current(ui);
    Frame::new()
        .fill(theme.bg_element)
        .stroke(Stroke::new(1.0, theme.border_default))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(shortcut)
                    .monospace()
                    .size(11.0)
                    .color(theme.text_primary),
            );
        })
        .response
}
