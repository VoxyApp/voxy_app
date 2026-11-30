//! Собственная dock-система — замена egui_dock.
//!
//! Поддерживает:
//! - неограниченную вложенность (Container внутри Container)
//! - drag&drop вкладок между контейнерами без паники
//! - стабильную геометрию (нет "прыжков" при ресайзе)
//! - Surface как обычный Container, а не отдельное egui::Window

pub mod context;
pub mod drag;
pub mod node;
pub mod render;
pub mod tab_manager;
pub mod tree;
pub mod area;

pub use context::{ExtraState, PopupKind, PopupState, Selection, TabContext, TabContextStore, TabId};
pub use drag::DragState;
pub use node::{Component, ComponentKind, SurfaceKey};
pub use render::DockRenderer;
pub use tab_manager::{EventKind, TabAction, TabEvent, TabManager};
pub use area::{ComponentRenderer, DockArea, DockCallbacks};
pub use node::DropEdge;
pub use tree::DockTree;
