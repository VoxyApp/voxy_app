//! Собственная реализация dock-системы — замена egui_dock.
//!
//! Поддерживает:
//! - неограниченную вложенность (Container внутри Container)
//! - drag&drop вкладок между контейнерами без паники
//! - стабильную геометрию (нет "прыжков" при ресайзе)
//! - Surface как обычный Container, а не отдельное egui::Window

pub mod node;
pub mod tree;
pub mod area;
pub mod drag;

pub use node::{Component, ComponentKind, DisplayMode, SurfaceKey};
pub use tree::DockTree;
pub use area::{DockArea, DockCallbacks, DropEdge, ComponentRenderer};
pub use drag::DragState;
