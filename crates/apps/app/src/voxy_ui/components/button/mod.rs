use egui::{Button, Response, Ui, WidgetText};

use crate::voxy_ui::VoxyTheme;

pub struct VoxyButton<'a> {
    inner: Button<'a>,
    primary: bool,
    small: bool,
    enabled: bool,
}

impl<'a> VoxyButton<'a> {
    pub fn new(text: impl Into<WidgetText>) -> Self {
        Self {
            inner: Button::new(text),
            primary: false,
            small: false,
            enabled: true,
        }
    }

    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn show(self, ui: &mut Ui, theme: &VoxyTheme) -> Response {
        let mut btn = self.inner;
        if self.primary {
            btn = btn.fill(theme.accent);
        }
        if self.small {
            btn = btn.small();
        }
        ui.add_enabled(self.enabled, btn)
    }
}

// --- ButtonExt: расширение egui::Button ------------------------------------

pub trait ButtonExt<'a> {
    fn voxy(self) -> VoxyButton<'a>;
    fn voxy_primary(self) -> VoxyButton<'a>;
    fn voxy_small(self) -> VoxyButton<'a>;
}

impl<'a> ButtonExt<'a> for Button<'a> {
    fn voxy(self) -> VoxyButton<'a> {
        VoxyButton {
            inner: self,
            primary: false,
            small: false,
            enabled: true,
        }
    }
    fn voxy_primary(self) -> VoxyButton<'a> {
        VoxyButton {
            inner: self,
            primary: true,
            small: false,
            enabled: true,
        }
    }
    fn voxy_small(self) -> VoxyButton<'a> {
        VoxyButton {
            inner: self,
            primary: false,
            small: true,
            enabled: true,
        }
    }
}

// --- VoxyUiExt: ui.add_voxy_* ----------------------------------------------

pub trait VoxyUiExt {
    fn add_voxy_button(&mut self, text: impl Into<WidgetText>, theme: &VoxyTheme) -> Response;
    fn add_voxy_primary(&mut self, text: impl Into<WidgetText>, theme: &VoxyTheme) -> Response;
    fn add_voxy_small(&mut self, text: impl Into<WidgetText>, theme: &VoxyTheme) -> Response;
    fn add_voxy_enabled(
        &mut self,
        enabled: bool,
        text: impl Into<WidgetText>,
        theme: &VoxyTheme,
    ) -> Response;
    fn add_voxy_primary_enabled(
        &mut self,
        enabled: bool,
        text: impl Into<WidgetText>,
        theme: &VoxyTheme,
    ) -> Response;
}

impl VoxyUiExt for Ui {
    fn add_voxy_button(&mut self, text: impl Into<WidgetText>, theme: &VoxyTheme) -> Response {
        VoxyButton::new(text).show(self, theme)
    }
    fn add_voxy_primary(&mut self, text: impl Into<WidgetText>, theme: &VoxyTheme) -> Response {
        VoxyButton::new(text).primary().show(self, theme)
    }
    fn add_voxy_small(&mut self, text: impl Into<WidgetText>, theme: &VoxyTheme) -> Response {
        VoxyButton::new(text).small().show(self, theme)
    }
    fn add_voxy_enabled(
        &mut self,
        enabled: bool,
        text: impl Into<WidgetText>,
        theme: &VoxyTheme,
    ) -> Response {
        VoxyButton::new(text).enabled(enabled).show(self, theme)
    }
    fn add_voxy_primary_enabled(
        &mut self,
        enabled: bool,
        text: impl Into<WidgetText>,
        theme: &VoxyTheme,
    ) -> Response {
        VoxyButton::new(text)
            .primary()
            .enabled(enabled)
            .show(self, theme)
    }
}
