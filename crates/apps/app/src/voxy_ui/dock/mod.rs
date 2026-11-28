pub mod context;
pub mod drag;
pub mod node;
pub mod render;
pub mod tab_manager;
pub mod tree;

// Новая dock-система (замена egui_dock) — основной путь
pub mod dock2;

pub use context::{PopupKind, PopupState, Selection, TabContext, TabContextStore, TabId, ExtraState};
pub use drag::DragState;
pub use node::{Component, ComponentKind, SurfaceKey};
pub use render::DockRenderer;
pub use tab_manager::{EventKind, TabAction, TabEvent, TabManager};
pub use tree::DockState;

// Re-export из dock2 (новые типы — замена старых)
pub use dock2::{DockArea, DockTree, DragState as Dock2DragState};
pub use dock2::node::{Component as Dock2Component, ComponentKind as Dock2ComponentKind, SurfaceKey as Dock2SurfaceKey};
