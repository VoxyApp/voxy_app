//! Dock-панель для egui: split/tab раскладка, встраиваемые вложенные доки и drop-области.
//!
//! Слои (сверху вниз зависимости идут только вниз):
//! `render` → `dnd` / `behavior` → `world` → `policy` / `ops` / `layout` → `tree` / `geometry` → `ids` / `caps` / `payload`.

pub mod behavior;
pub mod caps;
pub mod dnd;
pub mod geometry;
pub mod ids;
pub mod layout;
pub mod ops;
pub mod panel_cache;
pub mod payload;
pub mod policy;
pub mod render;
pub mod tree;
pub mod world;

pub use behavior::{
    ComponentBehavior, ComponentCx, ComponentRegistry, EmbedResponse, Env, HeaderActions,
    HeaderResponse, Outbox, drag_source, paint_grip, paint_inset,
};
pub use caps::*;
pub use geometry::{EDGE_FRACTION, MIN_EDGE_ZONE, drag_divider, edge_for_pointer, ghost_rect, split_sizes};
pub use ids::*;
pub use layout::{Entry, Layout};
pub use ops::*;
pub use payload::*;
pub use world::PanelCacheMode;
pub use render::{render_space, show_dock};
pub use tree::{DockTree, MIN_RATIO, Node, Scope, ratios_from_shares, shares};
pub use world::*;
