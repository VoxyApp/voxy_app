use egui::Sense;

use super::node::{Component, SurfaceKey};
use super::tree::DockState;

/// Состояние drag & drop для перетаскивания компонентов между поверхностями.
pub struct DragState {
    pub dragged: Option<Component>,
    pub source_surface: Option<SurfaceKey>,
    pub target_rect: Option<egui::Rect>,
}

impl Default for DragState {
    fn default() -> Self {
        Self {
            dragged: None,
            source_surface: None,
            target_rect: None,
        }
    }
}

impl DragState {
    /// Начать перетаскивание компонента.
    pub fn start(&mut self, comp: Component, surface: SurfaceKey) {
        self.dragged = Some(comp);
        self.source_surface = Some(surface);
    }

    /// Проверить, можно ли бросить на данный узел.
    pub fn can_drop_on(&self, _node: &super::node::Node) -> bool {
        self.dragged.is_some()
    }

    /// Завершить перетаскивание — переместить компонент в целевую поверхность.
    pub fn finish(&mut self, dock: &mut DockState, target: SurfaceKey) {
        if let Some(comp) = self.dragged.take() {
            if let Some(from) = self.source_surface.take() {
                dock.move_component(from, target, comp);
            }
        }
    }

    /// Отмена (если дроп не удался).
    pub fn cancel(&mut self) {
        self.dragged = None;
        self.source_surface = None;
        self.target_rect = None;
    }
}
