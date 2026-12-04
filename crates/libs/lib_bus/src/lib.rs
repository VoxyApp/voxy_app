//! Универсальная двухуровневая шина.

mod channels;
mod command;
mod coordinator;
mod error;
mod kind;
mod local;
mod publisher;

pub mod prelude;

pub use channels::{BusReceiver, BusReceiverAsync};
pub use command::{BusCommand, ControlCommand, PublisherCommand};
pub use coordinator::{Bus, BusHandler, BusSender};
pub use crossfire::TrySendError;
pub use error::{Error, Result};
pub use kind::{BusKind, OverflowPolicy};
pub use lib_thread::Priority;
pub use local::LocalBus;
pub use publisher::{Publisher, PublisherHandle, PublisherSender, PublisherSenderAsync};
