//! Errors for the bus layer.

use thiserror::Error;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("thread-free fanout requires DropNewest or Disconnect overflow policy")]
    LocalBlockingPolicy,
    #[error("channel closed")]
    ChannelClosed,

    #[error("publisher already exists: {identity:?}")]
    PublisherAlreadyExists { identity: lib_protocol::Identity },

    #[error("publisher not found: {identity:?}")]
    PublisherNotFound { identity: lib_protocol::Identity },

    #[error("subscriber already exists: pub={pub_identity:?}, sub={sub_identity:?}")]
    SubscriberAlreadyExists {
        pub_identity: lib_protocol::Identity,
        sub_identity: lib_protocol::Identity,
    },

    #[error("send failed")]
    SendFailed,

    #[error("join failed")]
    JoinFailed,
}
