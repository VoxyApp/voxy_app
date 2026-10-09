use iced::Color;

// Базовые фоны
pub const BG_ROOT: Color = Color::from_rgb8(0x14, 0x12, 0x10);
pub const BG_SURFACE: Color = Color::from_rgb8(0x1E, 0x1B, 0x19);
pub const BG_HOVER: Color = Color::from_rgb8(0x24, 0x21, 0x20);
pub const BG_DISABLED: Color = Color::from_rgb8(0x2E, 0x2A, 0x27);

// Текст
pub const TEXT_DARK: Color = Color::from_rgb8(0x0A, 0x0A, 0x0A);
pub const TEXT_LIGHT: Color = Color::from_rgb8(0xF2, 0xF0, 0xEB);
pub const TEXT_MUTED: Color = Color::from_rgb8(0xB8, 0xB8, 0xB0);
pub const TEXT_DISABLED: Color = Color::from_rgb8(0x5A, 0x55, 0x50);

// Primary (Зеленый)
pub const GREEN_BASE: Color = Color::from_rgb8(0x38, 0xA1, 0x69);
pub const GREEN_HOVER: Color = Color::from_rgb8(0x44, 0xAA, 0x73); // Base + 10% white
pub const GREEN_ACTIVE: Color = Color::from_rgb8(0x2E, 0x85, 0x55);

// Destructive (Красный)
pub const RED_BASE: Color = Color::from_rgb8(0xCF, 0x5C, 0x5C);
pub const RED_HOVER: Color = Color::from_rgb8(0xD5, 0x6E, 0x6E); // Base + 12% white
pub const RED_ACTIVE_TEXT: Color = Color::from_rgb8(0xFC, 0xA5, 0xA5);

// Границы
pub const BORDER_DEFAULT: Color = Color {
    a: 0.08,
    ..Color::WHITE
};
pub const BORDER_HOVER: Color = Color {
    a: 0.14,
    ..Color::WHITE
};
pub const BORDER_DISABLED: Color = Color::from_rgba8(0x3E, 0x3E, 0x3A, 0.6);
