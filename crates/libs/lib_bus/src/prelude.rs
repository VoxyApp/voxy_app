//! Удобный реэкспорт для пользователей шины.

pub use crate::error::{Error, Result};
pub use crate::{
    channels::{BusReceiver, BusReceiverAsync},
    coordinator::{Bus, BusHandler, BusSender},
    kind::BusKind,
    publisher::PublisherSender,
};
