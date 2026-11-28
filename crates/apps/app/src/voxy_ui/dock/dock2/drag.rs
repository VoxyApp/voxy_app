//! Drag & drop состояние для новой dock-системы.

use super::node::{Component, ComponentKind};

#[derive(Clone, Debug, Default)]
pub struct DragState {
    pub dragged: Option<Component>,
    pub source_path: Option<Vec<usize>>,
    pub target_rect: Option<egui::Rect>,
}

impl DragState {
    pub fn start(&mut self, comp: Component) {
        self.dragged = Some(comp);
        self.source_path = None;
    }

    pub fn cancel(&mut self) {
        self.dragged = None;
        self.source_path = None;
        self.target_rect = None;
    }

    pub fn is_dragging(&self) -> bool {
        self.dragged.is_some()
    }
}
