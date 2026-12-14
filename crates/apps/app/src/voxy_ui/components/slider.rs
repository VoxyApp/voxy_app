use crate::voxy_ui::theme::VoxyTheme;
use egui::{Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, Widget};
use std::borrow::Cow;
use std::fmt::Write;
use std::ops::RangeInclusive;
use voxy_common::str::StackStr;

pub(crate) struct VoxyPillSlider<'a> {
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    label: Cow<'a, str>,
    suffix: Cow<'a, str>,
    fill_color: Option<Color32>,
    enabled: bool,
}

impl<'a> VoxyPillSlider<'a> {
    pub(crate) fn new(
        value: &'a mut f32,
        range: RangeInclusive<f32>,
        label: impl Into<Cow<'a, str>>,
    ) -> Self {
        Self {
            value,
            range,
            label: label.into(),
            suffix: Cow::Borrowed("%"),
            fill_color: None,
            enabled: true,
        }
    }

    pub(crate) fn suffix(mut self, suffix: impl Into<Cow<'a, str>>) -> Self {
        self.suffix = suffix.into();
        self
    }

    pub(crate) fn fill_color(mut self, color: Color32) -> Self {
        self.fill_color = Some(color);
        self
    }

    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl<'a> Widget for VoxyPillSlider<'a> {
    fn ui(self, ui: &mut Ui) -> Response {
        let theme = VoxyTheme::current(ui);
        let desired_size = Vec2::new(ui.available_width(), 34.0);
        let sense = if self.enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, mut response) = ui.allocate_exact_size(desired_size, sense);

        let min = *self.range.start();
        let max = *self.range.end();

        if (self.enabled && response.dragged()) || response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                *self.value = min + t * (max - min);
                response.mark_changed();
            }
        }

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let t = ((*self.value - min) / (max - min)).clamp(0.0, 1.0);

            // 1. Фон трека
            painter.rect_filled(rect, theme.radius, theme.bg_element);

            // 2. Заполненная часть (с обрезкой по клипу, чтобы левые углы были скруглены)
            if t > 0.0 {
                let fill_w = rect.width() * t;
                let fill_rect = Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height()));
                let active_color = if !self.enabled {
                    theme.bg_active
                } else {
                    self.fill_color.unwrap_or(theme.accent)
                };

                painter
                    .with_clip_rect(fill_rect)
                    .rect_filled(rect, theme.radius, active_color);

                // Тонкая вертикальная риска на границе заливки
                let line_x = rect.left() + fill_w;
                painter.line_segment(
                    [
                        Pos2::new(line_x, rect.top() + 2.0),
                        Pos2::new(line_x, rect.bottom() - 2.0),
                    ],
                    Stroke::new(2.0, Color32::from_white_alpha(90)),
                );
            }

            // 3. Обводка
            let border = if response.hovered() && self.enabled {
                theme.border_default
            } else {
                theme.border_subtle
            };
            painter.rect_stroke(
                rect,
                theme.radius,
                Stroke::new(1.0, border),
                egui::StrokeKind::Inside,
            );

            // 4. Текст слева и значение справа
            let text_color = if self.enabled {
                theme.text_highlight
            } else {
                theme.text_muted
            };
            painter.text(
                Pos2::new(rect.left() + 12.0, rect.center().y),
                Align2::LEFT_CENTER,
                self.label.as_ref(),
                FontId::proportional(13.0),
                text_color,
            );

            let mut val_buf = StackStr::<32>::new();
            let val_text = if !self.enabled {
                "Locked"
            } else {
                let _ = write!(val_buf, "{:.0}{}", *self.value, self.suffix.as_ref());
                val_buf.as_str()
            };
            painter.text(
                Pos2::new(rect.right() - 12.0, rect.center().y),
                Align2::RIGHT_CENTER,
                val_text,
                FontId::proportional(13.0),
                text_color,
            );
        }

        response
    }
}
