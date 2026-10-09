// use app::ui::{self, ButtonVariant, button};
// use iced::theme::{Custom, Palette};
// use iced::widget::{checkbox, column, container, row, text};
// use iced::{Center, Color, Element, Fill, Subscription, Task, Theme};
// use std::sync::Arc;

// pub mod primitives {
//     use iced::Color;

//     // Нейтральная шкала
//     pub const C_141210: Color = Color::from_rgb8(0x14, 0x12, 0x10);
//     pub const C_1A1A1A: Color = Color::from_rgb8(0x1A, 0x1A, 0x1A);
//     pub const C_1E1B19: Color = Color::from_rgb8(0x1E, 0x1B, 0x19);
//     pub const C_242120: Color = Color::from_rgb8(0x24, 0x21, 0x20);
//     pub const C_2E2A27: Color = Color::from_rgb8(0x2E, 0x2A, 0x27);
//     pub const C_F2F0EB: Color = Color::from_rgb8(0xF2, 0xF0, 0xEB);
//     pub const C_B8B8B0: Color = Color::from_rgb8(0xB8, 0xB8, 0xB0);
//     pub const C_5A5550: Color = Color::from_rgb8(0x5A, 0x55, 0x50);

//     // Семантическая шкала
//     pub const C_38A169: Color = Color::from_rgb8(0x38, 0xA1, 0x69);
//     pub const C_76B896: Color = Color::from_rgb8(0x76, 0xB8, 0x96);
//     pub const C_CF5C5C: Color = Color::from_rgb8(0xCF, 0x5C, 0x5C);
//     pub const C_FCA5A5: Color = Color::from_rgb8(0xFC, 0xA5, 0xA5);
//     pub const C_D9822B: Color = Color::from_rgb8(0xD9, 0x82, 0x2B);
//     pub const C_FCD34D: Color = Color::from_rgb8(0xFC, 0xD3, 0x4D);
//     pub const C_3B82F6: Color = Color::from_rgb8(0x3B, 0x82, 0xF6);
//     pub const C_93C5FD: Color = Color::from_rgb8(0x93, 0xC5, 0xFD);
// }

// pub struct ThemeTokens {
//     pub bg_root: Color,
//     pub bg_card: Color,
//     pub bg_surface: Color,
//     pub bg_surface_hover: Color,
//     pub bg_elevated: Color,

//     pub text_primary: Color,
//     pub text_muted: Color,
//     pub border_subtle: Color,

//     pub success_base: Color,
//     pub success_soft: Color,
//     pub danger_base: Color,
//     pub danger_soft: Color,
//     pub warning_base: Color,
//     pub warning_soft: Color,
//     pub primary_base: Color,
//     pub primary_soft: Color,
// }

// pub const DARK_TOKENS: ThemeTokens = ThemeTokens {
//     bg_root: primitives::C_141210,
//     bg_card: primitives::C_1A1A1A,
//     bg_surface: primitives::C_1E1B19,
//     bg_surface_hover: primitives::C_242120,
//     bg_elevated: primitives::C_2E2A27,

//     text_primary: primitives::C_F2F0EB,
//     text_muted: primitives::C_B8B8B0,
//     border_subtle: primitives::C_5A5550,

//     success_base: primitives::C_38A169,
//     success_soft: primitives::C_76B896,
//     danger_base: primitives::C_CF5C5C,
//     danger_soft: primitives::C_FCA5A5,
//     warning_base: primitives::C_D9822B,
//     warning_soft: primitives::C_FCD34D,
//     primary_base: primitives::C_3B82F6,
//     primary_soft: primitives::C_93C5FD,
// };

// pub fn dark_palette() -> Palette {
//     Palette {
//         background: DARK_TOKENS.bg_root,
//         text: DARK_TOKENS.text_primary,
//         primary: DARK_TOKENS.primary_base,
//         success: DARK_TOKENS.success_base,
//         warning: DARK_TOKENS.warning_base,
//         danger: DARK_TOKENS.danger_base,
//     }
// }

// #[derive(Debug, Clone)]
// enum Message {
//     NextTheme,

//     Navigate(VoxyScreen),

//     Empty,
// }

// #[derive(Clone)]
// enum VoxyTheme {
//     Dark(Arc<Custom>),
//     Light(Arc<Custom>),
//     Cappuccino(Arc<Custom>),
//     Custom(Arc<Custom>),
// }

// impl VoxyTheme {
//     const fn name(&self) -> &'static str {
//         match self {
//             Self::Dark(_) => "Dark",
//             Self::Light(_) => "Light",
//             Self::Cappuccino(_) => "Cappuccino",
//             Self::Custom(_) => "Custom",
//         }
//     }

//     fn as_iced_theme(&self) -> Theme {
//         match self {
//             Self::Dark(c) => Theme::Custom(c.clone()),
//             Self::Light(c) => Theme::Custom(c.clone()),
//             Self::Cappuccino(c) => Theme::Custom(c.clone()),
//             Self::Custom(c) => Theme::Custom(c.clone()),
//         }
//     }
// }

// fn init_themes() -> Vec<VoxyTheme> {
//     let dark = Arc::new(Custom::new("Voxy Dark".to_string(), dark_palette()));

//     let light = Arc::new(Custom::new(
//         "Voxy Light".to_string(),
//         Palette {
//             background: Color::from_rgb8(245, 245, 250),
//             text: Color::from_rgb8(30, 30, 35),
//             primary: Color::from_rgb8(30, 102, 245),
//             success: Color::from_rgb8(64, 160, 43),
//             danger: Color::from_rgb8(210, 15, 57),
//             warning: Color::from_rgb8(223, 142, 29),
//         },
//     ));

//     let cappuccino = Arc::new(Custom::new(
//         "Voxy Cappuccino".to_string(),
//         Palette {
//             background: Color::from_rgb8(44, 34, 30),
//             text: Color::from_rgb8(237, 224, 212),
//             primary: Color::from_rgb8(176, 137, 104),
//             success: Color::from_rgb8(127, 147, 89),
//             danger: Color::from_rgb8(184, 80, 66),
//             warning: Color::from_rgb8(224, 159, 62),
//         },
//     ));

//     vec![
//         VoxyTheme::Dark(dark),
//         VoxyTheme::Light(light),
//         VoxyTheme::Cappuccino(cappuccino),
//     ]
// }

// struct Voxy {
//     themes: Vec<VoxyTheme>,
//     current_index: usize,
//     current_screen: VoxyScreen,
// }

// #[derive(Debug, Default, Clone)]
// enum VoxyScreen {
//     #[default]
//     Chats,
//     Theme,
// }

// impl Voxy {
//     fn new() -> (Self, Task<Message>) {
//         (
//             Self {
//                 current_screen: VoxyScreen::Chats,
//                 themes: init_themes(),
//                 current_index: 0,
//             },
//             Task::none(),
//         )
//     }

//     fn theme(&self) -> Theme {
//         self.themes[self.current_index].as_iced_theme()
//     }

//     fn update(&mut self, message: Message) -> Task<Message> {
//         match message {
//             Message::NextTheme => {
//                 self.current_index = (self.current_index + 1) % self.themes.len();
//             }

//             Message::Navigate(screen) => {
//                 self.current_screen = screen;
//             }

//             Message::Empty => {
//                 // nothing
//             }
//         }
//         Task::none()
//     }

//     fn chats_view(&self) -> Element<'_, Message> {
//         let content = column![
//             text!("Chats").size(30),
//             button(
//                 "Go to themes",
//                 ButtonVariant::Primary,
//                 Some(Message::Navigate(VoxyScreen::Theme))
//             ),
//         ]
//         .spacing(15)
//         .align_x(Center);

//         container(content)
//             .width(Fill)
//             .height(Fill)
//             .center_x(Fill)
//             .center_y(Fill)
//             .into()
//     }

//     fn theme_view(&self) -> Element<'_, Message> {
//         let current_theme = &self.themes[self.current_index];

//         let content = column![
//             text!("Theme: {}", current_theme.name()).size(30),
//             button("Next", ButtonVariant::Primary, Some(Message::NextTheme)),
//             button(
//                 "Go to chats",
//                 ButtonVariant::Secondary,
//                 Some(Message::Navigate(VoxyScreen::Chats))
//             ),
//             row![
//                 button("Confirm", ButtonVariant::Primary, Some(Message::Empty)),
//                 button("Cancel", ButtonVariant::Secondary, Some(Message::Empty)),
//                 button("Delete", ButtonVariant::Destructive, Some(Message::Empty)),
//                 button("Ghost", ButtonVariant::Ghost, Some(Message::Empty)),
//             ]
//             .spacing(12),
//             // Для состояния Disabled просто передаём `None` в `on_press`
//             row![
//                 button("Confirm", ButtonVariant::Primary, None),
//                 button("Cancel", ButtonVariant::Secondary, None),
//                 button("Delete", ButtonVariant::Destructive, None),
//                 button("Ghost", ButtonVariant::Ghost, None),
//             ]
//             .spacing(12),
//         ]
//         .spacing(15)
//         .align_x(Center);

//         container(content)
//             .width(Fill)
//             .height(Fill)
//             .center_x(Fill)
//             .center_y(Fill)
//             .into()
//     }

//     fn view(&self) -> Element<'_, Message> {
//         match self.current_screen {
//             VoxyScreen::Chats => self.chats_view(),
//             VoxyScreen::Theme => self.theme_view(),
//         }
//     }

//     fn subscription(&self) -> Subscription<Message> {
//         Subscription::none()
//     }
// }

// fn main() -> iced::Result {
//     // Используем .run_with(Voxy::new), так как new возвращает (Self, Task)
//     iced::application(Voxy::new, Voxy::update, Voxy::view)
//         .theme(Voxy::theme)
//         .subscription(Voxy::subscription)
//         .run()
// }

fn main() {}
