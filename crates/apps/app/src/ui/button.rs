use iced::widget::button::{Status, Style};
use iced::widget::{Button, text};
use iced::{Border, Color, Padding, Theme, border};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,     // Акцентный (success/confirm)
    Secondary,   // Поверхность с контуром (surface/cancel)
    Destructive, // Опасное действие (danger/delete)
    Ghost,       // Прозрачный текстовый
}

pub fn voxy_button_style(variant: ButtonVariant) -> impl Fn(&Theme, Status) -> Style {
    move |theme: &Theme, status: Status| {
        let palette = theme.palette();
        let radius = border::Radius::from(8.0);

        // Определяем мягкий цвет бордера на основе контраста с фоном темы
        let border_subtle = Color {
            a: 0.12,
            ..palette.text
        };
        let border_hover = Color {
            a: 0.24,
            ..palette.text
        };
        let disabled_bg = Color {
            a: 0.06,
            ..palette.text
        };
        let disabled_text = Color {
            a: 0.35,
            ..palette.text
        };

        match variant {
            ButtonVariant::Primary => match status {
                Status::Active => Style {
                    background: Some(palette.success.into()),
                    text_color: palette.background,
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Hovered => Style {
                    // Чуть светлее / мягче на наведение
                    background: Some(
                        Color {
                            r: (palette.success.r + 0.08).min(1.0),
                            g: (palette.success.g + 0.08).min(1.0),
                            b: (palette.success.b + 0.08).min(1.0),
                            a: palette.success.a,
                        }
                        .into(),
                    ),
                    text_color: palette.background,
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Pressed => Style {
                    // Чуть темнее при нажатии
                    background: Some(
                        Color {
                            r: (palette.success.r * 0.85),
                            g: (palette.success.g * 0.85),
                            b: (palette.success.b * 0.85),
                            a: palette.success.a,
                        }
                        .into(),
                    ),
                    text_color: palette.background,
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Disabled => Style {
                    background: Some(disabled_bg.into()),
                    text_color: disabled_text,
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
            },

            ButtonVariant::Secondary => match status {
                Status::Active => Style {
                    background: Some(
                        Color {
                            a: 0.05,
                            ..palette.text
                        }
                        .into(),
                    ),
                    text_color: palette.text,
                    border: Border {
                        color: border_subtle,
                        width: 1.0,
                        radius,
                    },
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Hovered => Style {
                    background: Some(
                        Color {
                            a: 0.10,
                            ..palette.text
                        }
                        .into(),
                    ),
                    text_color: palette.text,
                    border: Border {
                        color: border_hover,
                        width: 1.0,
                        radius,
                    },
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Pressed => Style {
                    background: Some(
                        Color {
                            a: 0.07,
                            ..palette.text
                        }
                        .into(),
                    ),
                    text_color: palette.text,
                    border: Border {
                        color: palette.success,
                        width: 1.5,
                        radius,
                    },
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Disabled => Style {
                    background: None,
                    text_color: disabled_text,
                    border: Border {
                        color: Color {
                            a: 0.05,
                            ..palette.text
                        },
                        width: 1.0,
                        radius,
                    },
                    shadow: Default::default(),
                    snap: false,
                },
            },

            ButtonVariant::Destructive => match status {
                Status::Active => Style {
                    background: Some(palette.danger.into()),
                    text_color: Color::WHITE,
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Hovered => Style {
                    background: Some(
                        Color {
                            r: (palette.danger.r + 0.08).min(1.0),
                            g: (palette.danger.g + 0.08).min(1.0),
                            b: (palette.danger.b + 0.08).min(1.0),
                            a: palette.danger.a,
                        }
                        .into(),
                    ),
                    text_color: Color::WHITE,
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Pressed => Style {
                    background: Some(palette.danger.scale_alpha(0.18).into()),
                    text_color: palette.danger,
                    border: Border {
                        color: palette.danger.scale_alpha(0.4),
                        width: 1.0,
                        radius,
                    },
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Disabled => Style {
                    background: Some(disabled_bg.into()),
                    text_color: disabled_text,
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
            },

            ButtonVariant::Ghost => match status {
                Status::Active => Style {
                    background: None,
                    text_color: Color {
                        a: 0.75,
                        ..palette.text
                    },
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Hovered => Style {
                    background: Some(
                        Color {
                            a: 0.08,
                            ..palette.text
                        }
                        .into(),
                    ),
                    text_color: palette.text,
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Pressed => Style {
                    background: Some(
                        Color {
                            a: 0.14,
                            ..palette.text
                        }
                        .into(),
                    ),
                    text_color: palette.text,
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
                Status::Disabled => Style {
                    background: None,
                    text_color: disabled_text,
                    border: Border::default().rounded(radius),
                    shadow: Default::default(),
                    snap: false,
                },
            },
        }
    }
}

pub fn button<'a, Message: Clone + 'a>(
    label: &'a str,
    variant: ButtonVariant,
    on_press: Option<Message>,
) -> Button<'a, Message> {
    let mut btn = iced::widget::button(text(label).size(14))
        .padding(Padding::from([8.0, 16.0]))
        .style(voxy_button_style(variant));

    if let Some(msg) = on_press {
        btn = btn.on_press(msg);
    }

    btn
}
