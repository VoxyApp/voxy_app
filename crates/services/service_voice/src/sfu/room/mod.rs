//! Комната: `RoomCoordinator` + `RoomHandle`.

mod coordinator;
pub mod handle;

pub use coordinator::{INTERNAL_SSRC, ROOM_EVENTS_ID, RoomConfig, RoomCoordinator};
pub use handle::{RoomHandle, RoomSender};
