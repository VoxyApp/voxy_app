//! Errors for the service_voice crate (audio + SFU).

use lib_models::voice_control::ErrorCode;
use thiserror::Error;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Vibraudio error: {0}")]
    Vibraudio(#[from] vibraudio::core::Error),

    #[error("QUIC error: {0}")]
    Quic(#[from] lib_transport::Error),

    #[error("Crypto error: {0}")]
    Crypto(#[from] lib_protocol::crypto::Error),

    #[error("Codec error: {0}")]
    Codec(#[from] lib_protocol::codec::CodecError),

    #[error("Bus error: {0}")]
    Bus(#[from] lib_bus::Error),

    #[error("Token error: {0}")]
    Token(#[from] lib_auth::token::Error),

    #[error("Auth error: {0}")]
    Auth(#[from] lib_auth::Error),

    #[error("Opus error: {0}")]
    Opus(&'static str),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Framework error: {0}")]
    Framework(#[from] service_framework::Error),

    #[error("Mp3 error: {0}")]
    Mp3(String),

    // --- SFU ---
    #[error("Room closed")]
    RoomClosed,

    #[error("Client not found")]
    ClientNotFound,

    #[error("Too many sources")]
    TooManySources,

    #[error("Duplicate local_ref: {local_ref}")]
    DuplicateLocalRef { local_ref: u64 },

    #[error("Source not found")]
    SourceNotFound,

    #[error("Cannot subscribe to self")]
    CannotSubscribeToSelf,

    #[error("SSRC range exhausted: {kind}")]
    SsrcRangeExhausted { kind: lib_protocol::SourceKind },

    #[error("Incoming voice actor closed")]
    IncomingClosed,

    #[error("Internal error: {0}")]
    Internal(String),
}

unsafe impl Send for Error {}

impl Error {
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Vibraudio(_)
            | Self::Opus(_)
            | Self::Mp3(_)
            | Self::Io(_)
            | Self::Crypto(_)
            | Self::Token(_)
            | Self::Auth(_)
            | Self::Codec(_)
            | Self::Framework(_)
            | Self::Internal(_) => ErrorCode::Internal,
            Self::Quic(_) | Self::Bus(_) => ErrorCode::Bus,
            Self::RoomClosed => ErrorCode::RoomClosed,
            Self::ClientNotFound => ErrorCode::ClientNotFound,
            Self::TooManySources => ErrorCode::TooManySources,
            Self::DuplicateLocalRef { .. } => ErrorCode::DuplicateLocalRef,
            Self::SourceNotFound => ErrorCode::SourceNotFound,
            Self::CannotSubscribeToSelf => ErrorCode::CannotSubscribeToSelf,
            Self::SsrcRangeExhausted { .. } => ErrorCode::SsrcRangeExhausted,
            Self::IncomingClosed => ErrorCode::IncomingClosed,
        }
    }
}
