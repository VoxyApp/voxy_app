use egui::{Color32, Context, CornerRadius, Id, Stroke, Ui, Visuals};

pub struct Palette;

impl Palette {
    // Espresso Surfaces
    pub const ESPRESSO_500: Color32 = Color32::from_rgb(0x35, 0x31, 0x2d);
    pub const ESPRESSO_600: Color32 = Color32::from_rgb(0x2e, 0x2a, 0x27);
    pub const ESPRESSO_700: Color32 = Color32::from_rgb(0x24, 0x21, 0x20);
    pub const ESPRESSO_800: Color32 = Color32::from_rgb(0x1e, 0x1b, 0x19);
    pub const ESPRESSO_900: Color32 = Color32::from_rgb(0x14, 0x12, 0x10);
    pub const ESPRESSO_950: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x1a);

    // Accents & Semantics (из UI Kit & design-tokens)
    pub const GREEN_300: Color32 = Color32::from_rgb(0x8f, 0xcf, 0xaf);
    pub const GREEN_400: Color32 = Color32::from_rgb(0x7f, 0xb8, 0x9a);
    pub const GREEN_500: Color32 = Color32::from_rgb(0x38, 0xa1, 0x69);
    pub const GREEN_600: Color32 = Color32::from_rgb(0x22, 0xc5, 0x5e);

    pub const RED_500: Color32 = Color32::from_rgb(0xcf, 0x5c, 0x5c); // Delete / Critical
    pub const AMBER_500: Color32 = Color32::from_rgb(0xea, 0xb3, 0x08); // Warning / Owner / Jitter
    pub const BLUE_500: Color32 = Color32::from_rgb(0x3b, 0x82, 0xf6); // Mod / Info / RAM
    pub const PURPLE_500: Color32 = Color32::from_rgb(0x8b, 0x5c, 0xf6); // Bot

    // Neutrals
    pub const WHITE: Color32 = Color32::from_rgb(0xf2, 0xf0, 0xeb);
    pub const LIGHT: Color32 = Color32::from_rgb(0xf5, 0xf5, 0xf5);
    pub const GRAY_500: Color32 = Color32::from_rgb(0x80, 0x7a, 0x75);
    pub const GRAY_700: Color32 = Color32::from_rgb(0x5a, 0x55, 0x50);
    pub const GRAY_800: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x8a);

    // Alpha Utilities (premultiplied: r_pre = r * a / 255)
    pub const WHITE_ALPHA_03: Color32 = Color32::from_rgba_premultiplied(0x08, 0x08, 0x08, 0x08);
    pub const WHITE_ALPHA_05: Color32 = Color32::from_rgba_premultiplied(0x0d, 0x0d, 0x0d, 0x0d);
    pub const WHITE_ALPHA_07: Color32 = Color32::from_rgba_premultiplied(0x12, 0x12, 0x12, 0x12);
    pub const WHITE_ALPHA_08: Color32 = Color32::from_rgba_premultiplied(0x14, 0x14, 0x14, 0x14);
    pub const WHITE_ALPHA_12: Color32 = Color32::from_rgba_premultiplied(0x21, 0x21, 0x21, 0x21);
    pub const GREEN_ALPHA_15: Color32 = Color32::from_rgba_premultiplied(0x08, 0x18, 0x10, 0x26);
    pub const GREEN_ALPHA_20: Color32 = Color32::from_rgba_premultiplied(0x0b, 0x20, 0x15, 0x33);
    pub const GREEN_ALPHA_35: Color32 = Color32::from_rgba_premultiplied(0x13, 0x38, 0x25, 0x59);
    pub const GREEN_ALPHA_75: Color32 = Color32::from_rgba_premultiplied(0x19, 0x93, 0x46, 0xbf);
    pub const RED_ALPHA_20: Color32 = Color32::from_rgba_premultiplied(0x29, 0x12, 0x12, 0x33);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemePreset {
    Espresso,
    TrueDark,
    WarmLinen,
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 3] = [
        ThemePreset::Espresso,
        ThemePreset::TrueDark,
        ThemePreset::WarmLinen,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemePreset::Espresso => "Espresso (Warm Dark)",
            ThemePreset::TrueDark => "True Dark (Slate)",
            ThemePreset::WarmLinen => "Warm Light (Linen)",
        }
    }

    pub fn build(self) -> VoxyTheme {
        match self {
            ThemePreset::Espresso => VoxyTheme::espresso(),
            ThemePreset::TrueDark => VoxyTheme::true_dark(),
            ThemePreset::WarmLinen => VoxyTheme::warm_linen(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct VoxyTheme {
    pub preset: ThemePreset,
    pub is_dark: bool,

    pub bg_canvas: Color32,
    pub bg_surface: Color32,
    pub bg_card: Color32,
    pub bg_element: Color32,
    pub bg_avatar: Color32,
    pub bg_banner: Color32,
    pub bg_hover: Color32,
    pub bg_active: Color32,

    pub text_primary: Color32,
    pub text_highlight: Color32,
    pub text_muted: Color32,
    pub text_subtle: Color32,

    pub border_default: Color32,
    pub border_subtle: Color32,
    pub border_card: Color32,

    pub accent: Color32,
    pub accent_light: Color32,
    pub accent_muted: Color32,
    pub status_online: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub info: Color32,

    pub radius: CornerRadius,
}

impl VoxyTheme {
    pub fn espresso() -> Self {
        Self {
            preset: ThemePreset::Espresso,
            is_dark: true,
            bg_canvas: Palette::ESPRESSO_900,
            bg_surface: Palette::ESPRESSO_800,
            bg_card: Palette::ESPRESSO_700,
            bg_element: Palette::ESPRESSO_600,
            bg_avatar: Palette::ESPRESSO_500,
            bg_banner: Palette::ESPRESSO_950,
            bg_hover: Palette::ESPRESSO_500,
            bg_active: Palette::GRAY_700,

            text_primary: Palette::WHITE,
            text_highlight: Palette::LIGHT,
            text_muted: Palette::GRAY_500,
            text_subtle: Palette::GRAY_800,

            border_default: Palette::GRAY_700,
            border_subtle: Palette::WHITE_ALPHA_08,
            border_card: Palette::WHITE_ALPHA_03,

            accent: Palette::GREEN_500,
            accent_light: Palette::GREEN_300,
            accent_muted: Palette::GREEN_400,
            status_online: Palette::GREEN_600,
            danger: Palette::RED_500,
            warning: Palette::AMBER_500,
            info: Palette::BLUE_500,

            radius: CornerRadius::same(8),
        }
    }

    pub fn true_dark() -> Self {
        Self {
            preset: ThemePreset::TrueDark,
            is_dark: true,
            bg_canvas: Color32::from_rgb(0x0f, 0x11, 0x15),
            bg_surface: Color32::from_rgb(0x16, 0x19, 0x1f),
            bg_card: Color32::from_rgb(0x1d, 0x21, 0x29),
            bg_element: Color32::from_rgb(0x25, 0x2a, 0x34),
            bg_avatar: Color32::from_rgb(0x2e, 0x34, 0x40),
            bg_banner: Color32::from_rgb(0x12, 0x14, 0x18),
            bg_hover: Color32::from_rgb(0x32, 0x38, 0x46),
            bg_active: Color32::from_rgb(0x43, 0x4c, 0x5e),

            text_primary: Color32::from_rgb(0xec, 0xef, 0xf4),
            text_highlight: Color32::WHITE,
            text_muted: Color32::from_rgb(0x88, 0x92, 0xa4),
            text_subtle: Color32::from_rgb(0x64, 0x6e, 0x80),

            border_default: Color32::from_rgb(0x3b, 0x42, 0x52),
            border_subtle: Palette::WHITE_ALPHA_08,
            border_card: Palette::WHITE_ALPHA_03,

            accent: Palette::GREEN_500,
            accent_light: Palette::GREEN_300,
            accent_muted: Palette::GREEN_400,
            status_online: Palette::GREEN_600,
            danger: Palette::RED_500,
            warning: Palette::AMBER_500,
            info: Palette::BLUE_500,

            radius: CornerRadius::same(8),
        }
    }

    pub fn warm_linen() -> Self {
        Self {
            preset: ThemePreset::WarmLinen,
            is_dark: false,
            bg_canvas: Color32::from_rgb(0xf4, 0xf1, 0xea),
            bg_surface: Color32::from_rgb(0xeb, 0xe6, 0xdc),
            bg_card: Color32::from_rgb(0xff, 0xfd, 0xf9),
            bg_element: Color32::from_rgb(0xe2, 0xdc, 0xd0),
            bg_avatar: Color32::from_rgb(0xd5, 0xce, 0xc0),
            bg_banner: Color32::from_rgb(0xe5, 0xdf, 0xd3),
            bg_hover: Color32::from_rgb(0xd8, 0xd1, 0xc3),
            bg_active: Color32::from_rgb(0xc8, 0xc0, 0xb0),

            text_primary: Color32::from_rgb(0x24, 0x20, 0x1c),
            text_highlight: Color32::from_rgb(0x12, 0x10, 0x0e),
            text_muted: Color32::from_rgb(0x6e, 0x67, 0x5f),
            text_subtle: Color32::from_rgb(0x8c, 0x84, 0x7b),

            border_default: Color32::from_rgb(0xc2, 0xb9, 0xaa),
            border_subtle: Color32::from_rgb(0xd6, 0xce, 0xc0),
            border_card: Color32::from_rgb(0xe0, 0xd8, 0xcb),

            accent: Color32::from_rgb(0x2f, 0x85, 0x5a),
            accent_light: Color32::from_rgb(0x38, 0xa1, 0x69),
            accent_muted: Color32::from_rgb(0x48, 0xbb, 0x78),
            status_online: Color32::from_rgb(0x22, 0xa8, 0x55),
            danger: Color32::from_rgb(0xc5, 0x30, 0x30),
            warning: Color32::from_rgb(0xd6, 0x9e, 0x2e),
            info: Color32::from_rgb(0x2b, 0x6c, 0xb0),

            radius: CornerRadius::same(8),
        }
    }

    fn storage_id() -> Id {
        Id::new("voxy_active_theme")
    }

    pub fn install(&self, ctx: &Context) {
        self.apply(ctx);
        ctx.data_mut(|d| d.insert_temp(Self::storage_id(), self.clone()));
    }

    pub fn current(ui: &Ui) -> Self {
        ui.ctx()
            .data(|d| d.get_temp::<Self>(Self::storage_id()))
            .unwrap_or_else(Self::espresso)
    }

    pub fn apply(&self, ctx: &Context) {
        let mut visuals = if self.is_dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.extreme_bg_color = self.bg_canvas;
        visuals.panel_fill = self.bg_surface;
        visuals.window_fill = self.bg_card;
        visuals.window_stroke = Stroke::new(1.0, self.border_subtle);

        let w = &mut visuals.widgets;
        w.noninteractive.bg_fill = self.bg_surface;
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text_muted);
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.border_card);
        w.noninteractive.corner_radius = self.radius;

        w.inactive.bg_fill = self.bg_element;
        w.inactive.fg_stroke = Stroke::new(1.0, self.text_primary);
        w.inactive.bg_stroke = Stroke::new(1.0, self.border_subtle);
        w.inactive.corner_radius = self.radius;

        w.hovered.bg_fill = self.bg_hover;
        w.hovered.fg_stroke = Stroke::new(1.0, self.text_highlight);
        w.hovered.bg_stroke = Stroke::new(1.0, self.border_default);
        w.hovered.corner_radius = self.radius;

        w.active.bg_fill = self.bg_active;
        w.active.fg_stroke = Stroke::new(1.0, self.text_highlight);
        w.active.bg_stroke = Stroke::new(1.0, self.accent);
        w.active.corner_radius = self.radius;

        visuals.selection.bg_fill = Palette::GREEN_ALPHA_35;
        visuals.selection.stroke = Stroke::new(1.0, self.accent);

        ctx.set_visuals(visuals);
        // Подписи не выделяются по умолчанию: выделяемый `Label` — это `Sense::click_and_drag`,
        // регистрация в плагине выделения и аллокации на каждый вызов, причём они растут, пока
        // указатель над текстом. Где выделение нужно, включается явно: `.selectable(true)`.
        ctx.all_styles_mut(|style| style.interaction.selectable_labels = false);
    }
}
