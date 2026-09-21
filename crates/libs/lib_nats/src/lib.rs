pub mod consumer;
pub mod message;

mod client;
mod error;

pub mod async_nats {
    pub use async_nats::*;
}

pub use client::NatsClient;
pub use error::{Error, Result};
