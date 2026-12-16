use thiserror::Error;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Error, Debug)]
#[cfg_attr(feature = "json", derive(serde::Serialize))]
pub enum Error {
    #[error("Serde JSON error: {0}")]
    #[cfg(feature = "json")]
    SerdeJson(String),

    #[error("Io error: {0}")]
    Io(String),

    #[error("Invalid signature length")]
    InvalidSignatureLength,

    #[error("Invalid signature")]
    InvalidSignature,

    #[error("Invalid token length")]
    InvalidTokenLength,

    #[error("Invalid header")]
    InvalidHeader,

    #[error("Empty payload")]
    EmptyPayload,

    #[error("Deserialization error: {0}")]
    Deserialization(String),

    #[error("Invalid key")]
    InvalidKey,

    #[error("Key path not set")]
    KeyPathNotSet,

    #[error("Invalid payload")]
    InvalidPayload,

    #[error("Invalid token: {0}")]
    InvalidToken(String),

    #[error("Serialize payload error")]
    SerializePayload,

    #[error("Keys initialization failed")]
    KeysInitializationFailed,

    #[error("Directory not exists: {0}")]
    DirectoryNotExists(String),

    #[error("Unsupported algorithm")]
    UnsupportedAlgorithm,

    #[error("Invalid base64")]
    InvalidBase64,

    #[error("Signing key required")]
    SigningKeyRequired,

    #[error("Key not found")]
    KeyNotFound,

    #[error("Invalid hex")]
    InvalidHex,

    #[error("Invalid DER public key length")]
    InvalidDerPublicKeyLength,

    #[error("Invalid DER private key length")]
    InvalidDerPrivateKeyLength,
    #[error("Token expired")]
    TokenExpired,
}

#[cfg(feature = "json")]
impl From<serde_json::Error> for Error {
    fn from(err: serde_json::Error) -> Self {
        Error::SerdeJson(err.to_string())
    }
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::Io(err.to_string())
    }
}
