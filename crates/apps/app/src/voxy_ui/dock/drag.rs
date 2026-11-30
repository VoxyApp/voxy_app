//! Drag & drop состояние для новой dock-системы.

use super::node::Component;

#[derive(Clone, Debug, Default)]
pub struct DragState {
    pub dragged: Option<Component>,
    pub source_path: Option<Vec<usize>>,
    pub target_rect: Option<egui::Rect>,
    /// Прямоугольник, который панель занимала до начала drag-а
    /// (по нему считается размер плавающего превью).
    pub source_rect: Option<egui::Rect>,
}

impl DragState {
    pub fn start(&mut self, comp: Component, source_rect: egui::Rect) {
        self.dragged = Some(comp);
        self.source_path = None;
        self.source_rect = Some(source_rect);
    }

    /// Начать drag без известной исходной геометрии (превью получит размер по умолчанию).
    pub fn start_detached(&mut self, comp: Component) {
        self.dragged = Some(comp);
        self.source_path = None;
        self.source_rect = None;
    }

    pub fn cancel(&mut self) {
        self.dragged = None;
        self.source_path = None;
        self.target_rect = None;
        self.source_rect = None;
    }

    pub fn is_dragging(&self) -> bool {
        self.dragged.is_some()
    }

    /// Перетаскивается ли именно этот компонент (для "прозрачного" оригинала).
    pub fn is_dragged(&self, id: crate::voxy_ui::dock::context::TabId) -> bool {
        self.dragged.as_ref().is_some_and(|d| d.id == id)
    }
}
