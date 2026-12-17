use crate::str::StackStr;
use egui::{Align2, Color32, FontId, Pos2, Response, Sense, Ui, Vec2, Widget};

/// Виджет для быстро меняющихся строк из `StackStr<N>` без выделения мышью.
/// Рисует `&str` напрямую через `painter.text(...)` без создания `String` и `Galley`.
pub struct StackText<'a, const N: usize> {
    text: &'a StackStr<N>,
    font_id: FontId,
    color: Color32,
    size: Vec2,
    align: Align2,
}

impl<'a, const N: usize> StackText<'a, N> {
    #[inline]
    pub fn new(text: &'a StackStr<N>, font_id: FontId, color: Color32, size: Vec2) -> Self {
        Self {
            text,
            font_id,
            color,
            size,
            align: Align2::LEFT_CENTER,
        }
    }

    #[inline]
    pub fn align(mut self, align: Align2) -> Self {
        self.align = align;
        self
    }
}

impl<'a, const N: usize> Widget for StackText<'a, N> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(self.size, Sense::hover());
        if ui.is_rect_visible(rect) {
            let anchor = self.align.pos_in_rect(&rect);
            ui.painter().text(
                anchor,
                self.align,
                self.text.as_str(),
                self.font_id,
                self.color,
            );
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_utils::alloc;
    use std::fmt::Write;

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
    fn stack_text_format_and_paint_zero_allocs() {
        let ctx = egui::Context::default();
        let mut buf = StackStr::<64>::new();

        write!(buf, "alloc/s: {}", 0).unwrap();
        let mut warm_output = ctx.run_ui(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.add(StackText::new(
                    &buf,
                    FontId::monospace(11.0),
                    Color32::WHITE,
                    Vec2::new(120.0, 16.0),
                ));
            });
        });
        warm_output.textures_delta.clear();

        let mut frame_output = ctx.run_ui(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let (allocs, bytes) = measure_allocs(|| {
                    buf.clear();
                    write!(buf, "alloc/s: {}", 128).unwrap();
                    ui.add(StackText::new(
                        &buf,
                        FontId::monospace(11.0),
                        Color32::WHITE,
                        Vec2::new(120.0, 16.0),
                    ));
                });
                assert_eq!(
                    allocs, 0,
                    "Форматирование и отрисовка StackText не должны аллоцировать"
                );
                assert_eq!(bytes, 0);
            });
        });
        frame_output.textures_delta.clear();
    }
}
