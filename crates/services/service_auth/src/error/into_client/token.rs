use axum::http::StatusCode;
use lib_token::Error;

use crate::error::{ClientError, IntoClientError};

impl IntoClientError for Error {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            Error::InvalidSignature
            | Error::InvalidToken(_)
            | Error::InvalidKey
            | Error::InvalidBase64
            | Error::InvalidHex
            | Error::UnsupportedAlgorithm => {
                (StatusCode::UNAUTHORIZED, ClientError::TOKEN_MALFORMED)
            }

            Error::InvalidTokenLength | Error::TokenExpired => {
                (StatusCode::UNAUTHORIZED, ClientError::TOKEN_EXPIRED)
            }

            Error::KeysInitializationFailed
            | Error::SigningKeyRequired
            | Error::KeyNotFound
            | Error::KeyPathNotSet
            | Error::SerializePayload
            | Error::InvalidSignatureLength
            | Error::InvalidDerPublicKeyLength
            | Error::InvalidDerPrivateKeyLength
            | Error::InvalidHeader
            | Error::EmptyPayload => (StatusCode::SERVICE_UNAVAILABLE, ClientError::SERVICE_ERROR),

            Error::DirectoryNotExists(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),

            Error::Deserialization(_) | Error::InvalidPayload => {
                (StatusCode::BAD_REQUEST, ClientError::PAYLOAD_INVALID)
            }

            Error::SerdeJson(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),

            Error::Io(_) => (StatusCode::SERVICE_UNAVAILABLE, ClientError::SERVICE_ERROR),
        }
    }
}
