pub mod consumer;
pub mod message;
pub mod topic;

mod client;
mod error;

#[cfg(any(test, feature = "dev"))]
pub mod tests;

pub mod async_nats {
    pub use async_nats::*;
}

pub use client::NatsClient;
pub use error::{Error, Result};
