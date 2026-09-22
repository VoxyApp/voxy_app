use crate::{error::IntoClientError, log::ClientError};
use axum::http::StatusCode;
use lib_auth::token::Error;

impl IntoClientError for Error {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            // 🔐 Authentication errors - 401 Unauthorized
            Error::InvalidSignature
            | Error::InvalidToken(_)
            | Error::InvalidKey
            | Error::InvalidBase64
            | Error::InvalidHex
            | Error::UnsupportedAlgorithm => {
                (StatusCode::UNAUTHORIZED, ClientError::TOKEN_MALFORMED)
            }

            // ⏰ Token expiration - 401 Unauthorized
            Error::InvalidTokenLength | Error::TokenExpired => {
                (StatusCode::UNAUTHORIZED, ClientError::TOKEN_EXPIRED)
            }

            // 🔑 Key errors - 503 Service Unavailable (временная недоступность)
            Error::KeysInitializationFailed
            | Error::SigningKeyRequired
            | Error::KeyNotFound
            | Error::SerializePayload
            | Error::InvalidSignatureLength
            | Error::InvalidDerPublicKeyLength
            | Error::InvalidDerPrivateKeyLength
            | Error::InvalidHeader
            | Error::EmptyPayload => (StatusCode::SERVICE_UNAVAILABLE, ClientError::SERVICE_ERROR),

            // ⚙️ Configuration errors - 500 Internal Server Error
            Error::DirectoryNotExists(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),

            // 📦 Deserialization errors - 400 Bad Request
            Error::Deserialization(_) | Error::InvalidPayload => {
                (StatusCode::BAD_REQUEST, ClientError::PAYLOAD_INVALID)
            }

            // 🌐 External errors
            Error::SerdeJson(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),
            Error::Io(_) => (StatusCode::SERVICE_UNAVAILABLE, ClientError::SERVICE_ERROR),
        }
    }
}
