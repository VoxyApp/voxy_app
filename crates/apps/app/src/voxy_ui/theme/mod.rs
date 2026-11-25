use egui::{Color32, Context, CornerRadius, Stroke, Visuals};

#[derive(Clone, Debug)]
pub struct VoxyTheme {
    pub name: String,

    pub bg_panel: Color32,
    pub bg_widget: Color32,
    pub bg_widget_hover: Color32,
    pub bg_widget_active: Color32,
    pub bg_widget_disabled: Color32,

    pub text_normal: Color32,
    pub text_disabled: Color32,
    pub accent: Color32,
    pub border_color: Color32,
    pub corner_radius: CornerRadius,
}

impl VoxyTheme {
    pub fn dark() -> Self {
        Self {
            name: "Dark".into(),
            bg_panel: Color32::from_rgb(30, 30, 35),
            bg_widget: Color32::from_rgb(45, 45, 55),
            bg_widget_hover: Color32::from_rgb(60, 60, 75),
            bg_widget_active: Color32::from_rgb(80, 80, 100),
            bg_widget_disabled: Color32::from_rgb(40, 40, 45),
            text_normal: Color32::from_rgb(220, 220, 230),
            text_disabled: Color32::from_rgb(100, 100, 110),
            accent: Color32::from_rgb(100, 150, 255),
            border_color: Color32::from_rgb(70, 70, 80),
            corner_radius: CornerRadius::same(4),
        }
    }

    pub fn light() -> Self {
        Self {
            name: "Light".into(),
            bg_panel: Color32::from_rgb(245, 246, 248),
            bg_widget: Color32::from_rgb(230, 232, 236),
            bg_widget_hover: Color32::from_rgb(215, 218, 224),
            bg_widget_active: Color32::from_rgb(200, 204, 212),
            bg_widget_disabled: Color32::from_rgb(238, 239, 242),
            text_normal: Color32::from_rgb(30, 30, 36),
            text_disabled: Color32::from_rgb(150, 152, 158),
            accent: Color32::from_rgb(60, 120, 220),
            border_color: Color32::from_rgb(200, 203, 210),
            corner_radius: CornerRadius::same(4),
        }
    }

    pub fn brown() -> Self {
        Self {
            name: "Brown".into(),
            bg_panel: Color32::from_rgb(58, 44, 34),
            bg_widget: Color32::from_rgb(78, 60, 46),
            bg_widget_hover: Color32::from_rgb(94, 72, 54),
            bg_widget_active: Color32::from_rgb(110, 84, 62),
            bg_widget_disabled: Color32::from_rgb(66, 52, 42),
            text_normal: Color32::from_rgb(235, 225, 210),
            text_disabled: Color32::from_rgb(140, 120, 100),
            accent: Color32::from_rgb(210, 150, 90),
            border_color: Color32::from_rgb(100, 78, 58),
            corner_radius: CornerRadius::same(4),
        }
    }

    /// Применяет тему глобально к контексту egui.
    pub fn apply(&self, ctx: &Context) {
        let mut visuals = if self.bg_panel.r() > 128 {
            Visuals::light()
        } else {
            Visuals::dark()
        };

        visuals.panel_fill = self.bg_panel;
        visuals.window_fill = self.bg_panel;

        let w = &mut visuals.widgets;

        // Неинтерактивные элементы и disabled-виджеты (egui использует
        // именно `noninteractive` для `ui.add_enabled(false, ...)`).
        w.noninteractive.bg_fill = self.bg_widget_disabled;
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text_disabled);
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.border_color);
        w.noninteractive.corner_radius = self.corner_radius;

        // Обычное состояние.
        w.inactive.bg_fill = self.bg_widget;
        w.inactive.fg_stroke = Stroke::new(1.0, self.text_normal);
        w.inactive.bg_stroke = Stroke::new(1.0, self.border_color);
        w.inactive.corner_radius = self.corner_radius;

        // Наведение.
        w.hovered.bg_fill = self.bg_widget_hover;
        w.hovered.fg_stroke = Stroke::new(1.0, self.accent);
        w.hovered.bg_stroke = Stroke::new(1.0, self.accent);
        w.hovered.corner_radius = self.corner_radius;

        // Нажатие / фокус.
        w.active.bg_fill = self.bg_widget_active;
        w.active.fg_stroke = Stroke::new(1.0, self.text_normal);
        w.active.bg_stroke = Stroke::new(1.0, self.accent);
        w.active.corner_radius = self.corner_radius;

        // Открытое меню.
        w.open.bg_fill = self.bg_widget_disabled;
        w.open.fg_stroke = Stroke::new(1.0, self.text_disabled);
        w.open.corner_radius = self.corner_radius;

        // Выделение.
        visuals.selection.bg_fill = self.accent.linear_multiply(0.3);
        visuals.selection.stroke = Stroke::new(1.0, self.accent);

        ctx.set_visuals(visuals);
    }
}
