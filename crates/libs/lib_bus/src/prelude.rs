//! Удобный реэкспорт для пользователей шины.

pub use crate::error::{Error, Result};
pub use crate::{
    TrySendError,
    channels::{BusReceiver, BusReceiverAsync},
    coordinator::{Bus, BusHandler, BusSender},
    kind::{BusKind, OverflowPolicy},
    local::LocalBus,
    publisher::{PublisherSender, PublisherSenderAsync},
};
