use crate::voxy_ui::theme::{Palette, VoxyTheme};
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2, Widget, WidgetText,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ButtonVariant {
    Primary,      // Confirm (#38A169)
    Secondary,    // Surface (#2E2A27)
    Danger,       // Delete (#CF5C5C)
    DangerSubtle, // Quiet danger (red tint + subtle red border)
    Ghost,        // Transparent
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ForcedButtonState {
    None,
    Hover,
    Active,
    Focus,
}

pub(crate) struct VoxyButton {
    text: WidgetText,
    variant: ButtonVariant,
    min_size: Vec2,
    enabled: bool,
    forced_state: ForcedButtonState,
}

impl VoxyButton {
    pub(crate) fn new(text: impl Into<WidgetText>) -> Self {
        Self {
            text: text.into(),
            variant: ButtonVariant::Secondary,
            min_size: Vec2::new(0.0, 32.0),
            enabled: true,
            forced_state: ForcedButtonState::None,
        }
    }

    pub(crate) fn primary(mut self) -> Self {
        self.variant = ButtonVariant::Primary;
        self
    }

    pub(crate) fn danger(mut self) -> Self {
        self.variant = ButtonVariant::Danger;
        self
    }

    pub(crate) fn danger_subtle(mut self) -> Self {
        self.variant = ButtonVariant::DangerSubtle;
        self
    }

    pub(crate) fn ghost(mut self) -> Self {
        self.variant = ButtonVariant::Ghost;
        self
    }

    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(crate) fn force_hover(mut self) -> Self {
        self.forced_state = ForcedButtonState::Hover;
        self
    }

    pub(crate) fn force_active(mut self) -> Self {
        self.forced_state = ForcedButtonState::Active;
        self
    }

    pub(crate) fn force_focus(mut self) -> Self {
        self.forced_state = ForcedButtonState::Focus;
        self
    }

    pub(crate) fn small(mut self) -> Self {
        self.min_size = Vec2::new(24.0, 24.0);
        self
    }

    pub(crate) fn icon(mut self) -> Self {
        self.min_size = Vec2::splat(32.0);
        self
    }

    pub(crate) fn full_width(mut self, ui: &Ui) -> Self {
        self.min_size = Vec2::new(ui.available_width(), self.min_size.y);
        self
    }

    pub(crate) fn min_size(mut self, min_size: Vec2) -> Self {
        self.min_size = min_size;
        self
    }
}

impl Widget for VoxyButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let theme = VoxyTheme::current(ui);
        let padding = Vec2::new(14.0, 6.0);

        let galley = self.text.into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Button,
        );

        let desired_w = (galley.size().x + padding.x * 2.0).max(self.min_size.x);
        let desired_h = (galley.size().y + padding.y * 2.0).max(self.min_size.y);
        let desired_size = Vec2::new(desired_w, desired_h);

        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(desired_size, sense);

        if ui.is_rect_visible(rect) {
            let is_pressed = self.enabled
                && (response.is_pointer_button_down_on()
                    || self.forced_state == ForcedButtonState::Active);
            let is_hovered = self.enabled
                && (response.hovered() || self.forced_state == ForcedButtonState::Hover);
            let is_focused = self.enabled
                && (response.has_focus() || self.forced_state == ForcedButtonState::Focus);

            let (bg, fg, stroke, outer_ring) = if !self.enabled {
                match self.variant {
                    ButtonVariant::Primary => (
                        Color32::from_rgb(0x1f, 0x3b, 0x2c),
                        Color32::from_rgb(0x69, 0x8f, 0x7b),
                        Stroke::new(1.0, Palette::GREEN_ALPHA_20),
                        None,
                    ),
                    ButtonVariant::Danger | ButtonVariant::DangerSubtle => (
                        Color32::from_rgb(0x36, 0x22, 0x22),
                        Color32::from_rgb(0x8e, 0x5c, 0x5c),
                        Stroke::new(1.0, Palette::RED_ALPHA_20),
                        None,
                    ),
                    _ => (
                        theme.bg_surface,
                        theme.text_subtle,
                        Stroke::new(1.0, theme.border_card),
                        None,
                    ),
                }
            } else {
                match self.variant {
                    ButtonVariant::Primary => {
                        if is_pressed {
                            (
                                Color32::from_rgb(0x27, 0x79, 0x4d),
                                theme.text_highlight,
                                Stroke::new(1.0, theme.accent_light),
                                None,
                            )
                        } else if is_hovered {
                            (
                                Color32::from_rgb(0x42, 0xb5, 0x77),
                                Color32::WHITE,
                                Stroke::new(1.0, theme.accent_light),
                                None,
                            )
                        } else if is_focused {
                            (
                                theme.accent,
                                theme.text_highlight,
                                Stroke::new(1.5, theme.accent_light),
                                Some(Palette::GREEN_ALPHA_35),
                            )
                        } else {
                            (theme.accent, theme.text_highlight, Stroke::NONE, None)
                        }
                    }
                    ButtonVariant::Secondary => {
                        if is_pressed {
                            (
                                theme.bg_card,
                                theme.text_highlight,
                                Stroke::new(1.0, theme.accent),
                                None,
                            )
                        } else if is_hovered {
                            (
                                theme.bg_hover,
                                theme.text_highlight,
                                Stroke::new(1.0, theme.border_default),
                                None,
                            )
                        } else if is_focused {
                            (
                                theme.bg_element,
                                theme.text_highlight,
                                Stroke::new(1.5, theme.accent),
                                Some(Palette::GREEN_ALPHA_20),
                            )
                        } else {
                            (
                                theme.bg_element,
                                theme.text_primary,
                                Stroke::new(1.0, theme.border_subtle),
                                None,
                            )
                        }
                    }
                    ButtonVariant::Danger => {
                        if is_pressed {
                            (
                                Color32::from_rgb(0xa3, 0x43, 0x43),
                                theme.text_highlight,
                                Stroke::new(1.0, Color32::from_rgb(0xe8, 0x8a, 0x8a)),
                                None,
                            )
                        } else if is_hovered {
                            (
                                Color32::from_rgb(0xdf, 0x6c, 0x6c),
                                Color32::WHITE,
                                Stroke::new(1.0, Color32::from_rgb(0xf0, 0x99, 0x99)),
                                None,
                            )
                        } else if is_focused {
                            (
                                theme.danger,
                                theme.text_highlight,
                                Stroke::new(1.5, Color32::WHITE),
                                Some(Palette::RED_ALPHA_20),
                            )
                        } else {
                            (theme.danger, theme.text_highlight, Stroke::NONE, None)
                        }
                    }
                    ButtonVariant::DangerSubtle => {
                        if is_hovered || is_pressed {
                            (
                                Color32::from_rgb(0x4a, 0x26, 0x26),
                                Color32::from_rgb(0xf2, 0x8b, 0x8b),
                                Stroke::new(1.0, theme.danger),
                                None,
                            )
                        } else {
                            (
                                Palette::RED_ALPHA_20,
                                theme.danger,
                                Stroke::new(1.0, Color32::from_rgb(0x6e, 0x35, 0x35)),
                                None,
                            )
                        }
                    }
                    ButtonVariant::Ghost => {
                        if is_pressed {
                            (
                                theme.bg_element,
                                theme.text_highlight,
                                Stroke::new(1.0, theme.border_subtle),
                                None,
                            )
                        } else if is_hovered {
                            (
                                Palette::WHITE_ALPHA_07,
                                theme.text_highlight,
                                Stroke::new(1.0, theme.border_subtle),
                                None,
                            )
                        } else if is_focused {
                            (
                                Color32::TRANSPARENT,
                                theme.text_highlight,
                                Stroke::new(1.0, theme.accent),
                                None,
                            )
                        } else {
                            (Color32::TRANSPARENT, theme.text_muted, Stroke::NONE, None)
                        }
                    }
                }
            };

            let painter = ui.painter();
            if let Some(ring_col) = outer_ring {
                painter.rect_stroke(
                    rect.expand(2.0),
                    CornerRadius::same(10),
                    Stroke::new(2.0, ring_col),
                    StrokeKind::Outside,
                );
            }

            let draw_rect = if is_pressed {
                rect.translate(Vec2::new(0.0, 0.5))
            } else {
                rect
            };

            painter.rect_filled(draw_rect, theme.radius, bg);
            if stroke != Stroke::NONE {
                painter.rect_stroke(draw_rect, theme.radius, stroke, StrokeKind::Inside);
            }

            let text_pos = Pos2::new(
                draw_rect.center().x - galley.size().x * 0.5,
                draw_rect.center().y - galley.size().y * 0.5,
            );
            painter.galley(text_pos, galley, fg);

            if is_hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            } else if response.hovered() && !self.enabled {
                ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            }
        }

        response
    }
}
