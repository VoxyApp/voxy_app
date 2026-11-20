//! Generic runtime errors. Service-specific errors stay in their crates.

use thiserror::Error;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("channel closed")]
    ChannelClosed,

    #[error("auth failed: {0}")]
    Auth(String),

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("handshake timeout")]
    HandshakeTimeout,

    #[error("register timeout")]
    RegisterTimeout,

    #[error("service join: {0}")]
    ServiceJoin(#[from] tokio::task::JoinError),

    #[error("quic: {0}")]
    Quic(#[from] lib_transport::Error),

    #[error("internal: {0}")]
    Internal(String),
}
