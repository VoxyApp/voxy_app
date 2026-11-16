use thiserror::Error;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Error, Debug)]
pub enum Error {
    #[error("Codec error: {0}")]
    #[cfg(feature = "codec")]
    Codec(#[from] crate::codec::CodecError),

    #[error("Unsupported protocol version, expected: {0}, got {1}")]
    UnsupportedVersion(u16, u16),

    #[error("Buffer too short, expected: {0}, got {1}")]
    BufferTooShort(usize, usize),

    #[error("Invalid UserId tag: {0}")]
    UserIdTag(u8),

    #[error("Envelope header error: {0}")]
    #[cfg(feature = "envelope")]
    EnvelopeHeader(#[from] crate::envelope::EnvelopeHeaderError),

    #[error("Invalid message format: {0}")]
    InvalidFormat(String),

    #[error("Missing field: {0}")]
    MissingField(String),

    #[error("Unknown command: {0}")]
    UnknownCommand(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("UTF-8 error: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),

    #[cfg(feature = "identifiers")]
    #[error("UUID error: {0}")]
    Uuid(#[from] uuid::Error),

    #[error("Invalid StreamType bytes length: need {0} bytes, have {1}")]
    InvalidStreamTypeLength(usize, usize),

    #[error("Invalid PermMask value")]
    InvalidPermMask,
    #[error("Invalid sha256 hash length")]
    InvalidSha256HashLength,
    #[error("Invalid blake3 hash length")]
    InvalidBlake3HashLength,
    #[error("Unknown command type: {0}")]
    UnknownCommandType(u8),
    #[error("Unknown event type: {0}")]
    UnknownEventType(u8),
    #[error("Unknown service: {0}")]
    UnknownService(u16),
    #[error("Unknown StreamType: {0}")]
    UnknownStreamType(u16),
    #[error("Unknown Region: {0}")]
    UnknownRegion(u8),
    #[error("Unknown TrustLevel: {0}")]
    UnknownTrustLevel(u8),
    #[error("Unknown SourceKind: {0}")]
    UnknownSourceKind(u32),

    #[error("Unknown ChatCommandType: {0}")]
    UnknownChatCommandType(u8),

    #[error("Unknown ChatEventType: {0}")]
    UnknownChatEventType(u8),

    #[error("Unknown voice control command type: {0}")]
    UnknownVoiceControlCommandType(u8),

    #[error("Unknown voice control event type: {0}")]
    UnknownVoiceControlEventType(u8),

    #[error("Unknown voice gateway command type: {0}")]
    UnknownGatewayCommandType(u8),

    #[error("Unknown voice gateway event type: {0}")]
    UnknownGatewayEventType(u8),
}
