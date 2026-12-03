use crate::str::SharedStr;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, FontId, Galley, Label, Response, TextWrapMode, Ui, Widget, WidgetText};
use std::sync::Arc;

/// Долгоживущее состояние текста с кешированным `Arc<Galley>`.
/// Пересчитывает вёрстку только при изменении текста, цвета, шрифта, ширины переноса или DPI.
#[derive(Clone)]
pub struct VoxyTextCache {
    text: SharedStr,
    font_id: FontId,
    color: Color32,
    wrap_mode: TextWrapMode,
    cached_galley: Option<Arc<Galley>>,
    last_wrap_width: f32,
    last_ppp: f32,
    last_override_color: Option<Color32>,
}

impl Default for VoxyTextCache {
    fn default() -> Self {
        Self::new(
            SharedStr::EMPTY,
            FontId::monospace(11.0),
            Color32::PLACEHOLDER,
        )
    }
}

impl VoxyTextCache {
    pub fn new(text: impl Into<SharedStr>, font_id: FontId, color: Color32) -> Self {
        Self {
            text: text.into(),
            font_id,
            color,
            wrap_mode: TextWrapMode::Extend,
            cached_galley: None,
            last_wrap_width: f32::NAN,
            last_ppp: f32::NAN,
            last_override_color: None,
        }
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        self.text.as_str()
    }

    #[inline]
    pub fn is_cached(&self) -> bool {
        self.cached_galley.is_some()
    }

    #[inline]
    pub fn set_text(&mut self, text: impl Into<SharedStr>) {
        let next = text.into();
        if self.text != next {
            self.text = next;
            self.cached_galley = None;
        }
    }

    #[inline]
    pub fn set_str(&mut self, s: &str) {
        if self.text.as_str() != s {
            self.text = SharedStr::from(s.to_owned());
            self.cached_galley = None;
        }
    }

    #[inline]
    pub fn set_color(&mut self, color: Color32) {
        if self.color != color {
            self.color = color;
            self.cached_galley = None;
        }
    }

    #[inline]
    pub fn set_font(&mut self, font_id: FontId) {
        if self.font_id != font_id {
            self.font_id = font_id;
            self.cached_galley = None;
        }
    }

    #[inline]
    pub fn set_wrap_mode(&mut self, wrap_mode: TextWrapMode) {
        if self.wrap_mode != wrap_mode {
            self.wrap_mode = wrap_mode;
            self.cached_galley = None;
        }
    }

    pub fn get_or_build_galley(&mut self, ui: &Ui) -> Arc<Galley> {
        let wrap_width = match self.wrap_mode {
            TextWrapMode::Extend => f32::INFINITY,
            _ => ui.available_width(),
        };
        let ppp = ui.ctx().pixels_per_point();
        let override_color = ui.visuals().override_text_color;

        let dirty = self.cached_galley.is_none()
            || (self.last_wrap_width - wrap_width).abs() > 0.5
            || self.last_ppp != ppp
            || self.last_override_color != override_color;

        if dirty {
            let resolved_color = if self.color == Color32::PLACEHOLDER {
                override_color.unwrap_or_else(|| ui.visuals().text_color())
            } else {
                override_color.unwrap_or(self.color)
            };

            let mut job = LayoutJob::single_section(
                self.text.as_str().to_owned(),
                TextFormat {
                    font_id: self.font_id.clone(),
                    color: resolved_color,
                    ..Default::default()
                },
            );
            job.wrap = TextWrapping::from_wrap_mode_and_width(self.wrap_mode, wrap_width);

            let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
            self.cached_galley = Some(galley);
            self.last_wrap_width = wrap_width;
            self.last_ppp = ppp;
            self.last_override_color = override_color;
        }

        Arc::clone(self.cached_galley.as_ref().unwrap())
    }

    #[inline]
    pub fn widget(&mut self) -> VoxyText<'_> {
        VoxyText {
            cache: self,
            selectable: true,
        }
    }
}

/// Виджет-обёртка для встраивания в `egui::Ui` через `ui.add(...)`.
pub struct VoxyText<'a> {
    cache: &'a mut VoxyTextCache,
    selectable: bool,
}

impl<'a> VoxyText<'a> {
    #[inline]
    pub fn selectable(mut self, selectable: bool) -> Self {
        self.selectable = selectable;
        self
    }

    #[inline]
    pub fn wrap_mode(mut self, wrap_mode: TextWrapMode) -> Self {
        self.cache.set_wrap_mode(wrap_mode);
        self
    }

    #[inline]
    pub fn color(mut self, color: Color32) -> Self {
        self.cache.set_color(color);
        self
    }

    #[inline]
    pub fn font(mut self, font_id: FontId) -> Self {
        self.cache.set_font(font_id);
        self
    }
}

impl<'a> Widget for VoxyText<'a> {
    fn ui(self, ui: &mut Ui) -> Response {
        let galley = self.cache.get_or_build_galley(ui);
        ui.add(Label::new(WidgetText::Galley(galley)).selectable(self.selectable))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc;

    fn measure_allocs<F: FnOnce()>(f: F) -> (u64, u64) {
        let before = alloc::tracker::thread_snapshot();
        f();
        let after = alloc::tracker::thread_snapshot();
        (
            after.count.saturating_sub(before.count),
            after.bytes.saturating_sub(before.bytes),
        )
    }

    #[test]
    fn unchanged_setters_do_not_allocate_or_invalidate() {
        let ctx = egui::Context::default();
        let mut cache = VoxyTextCache::new(
            SharedStr::from_static("stable_label"),
            FontId::monospace(11.0),
            Color32::WHITE,
        );

        let mut output = ctx.run_ui(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = cache.get_or_build_galley(ui);
            });
        });
        output.textures_delta.clear();
        assert!(cache.is_cached());
        let prev_ptr = Arc::as_ptr(cache.cached_galley.as_ref().unwrap());

        let (allocs, bytes) = measure_allocs(|| {
            cache.set_text(SharedStr::from_static("stable_label"));
            cache.set_str("stable_label");
            cache.set_color(Color32::WHITE);
            cache.set_font(FontId::monospace(11.0));
            cache.set_wrap_mode(TextWrapMode::Extend);
        });

        assert_eq!(allocs, 0);
        assert_eq!(bytes, 0);
        assert!(cache.is_cached());
        assert_eq!(Arc::as_ptr(cache.cached_galley.as_ref().unwrap()), prev_ptr);
    }

    #[test]
    fn changes_invalidate_cached_galley() {
        let ctx = egui::Context::default();
        let mut cache = VoxyTextCache::new(
            SharedStr::from_static("initial"),
            FontId::monospace(11.0),
            Color32::WHITE,
        );

        let prime_galley = |cache: &mut VoxyTextCache| {
            let mut output = ctx.run_ui(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = cache.get_or_build_galley(ui);
                });
            });
            output.textures_delta.clear();
            assert!(cache.is_cached());
        };

        prime_galley(&mut cache);
        cache.set_text(SharedStr::from_static("updated"));
        assert!(!cache.is_cached());

        prime_galley(&mut cache);
        cache.set_color(Color32::RED);
        assert!(!cache.is_cached());

        prime_galley(&mut cache);
        cache.set_font(FontId::proportional(14.0));
        assert!(!cache.is_cached());

        prime_galley(&mut cache);
        cache.set_wrap_mode(TextWrapMode::Wrap);
        assert!(!cache.is_cached());
    }

    #[test]
    fn steady_state_frame_render_has_zero_allocations() {
        let ctx = egui::Context::default();
        let mut cache = VoxyTextCache::new(
            SharedStr::from_static("hello_voxy"),
            FontId::monospace(11.0),
            Color32::WHITE,
        );

        let mut warm_output = ctx.run_ui(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.add(cache.widget().selectable(true));
            });
        });
        warm_output.textures_delta.clear();
        assert!(cache.is_cached());

        let mut frame_output = ctx.run_ui(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let (allocs, bytes) = measure_allocs(|| {
                    ui.add(cache.widget().selectable(true));
                });
                assert_eq!(
                    allocs, 0,
                    "Установившийся рендер VoxyText не должен аллоцировать"
                );
                assert_eq!(bytes, 0);
            });
        });
        frame_output.textures_delta.clear();
    }
}
