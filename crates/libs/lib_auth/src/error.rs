//! Main Crate Error

use derive_more::derive::From;
use serde::Serialize;
use strum_macros::{AsRefStr, Display};

use crate::errors::{
    AuthorizeError, ConfirmationError, FormatError, LoginError, MatchingError, MissingError,
    NotFoundError, RegisterError, SecurityError, SessionError, TokenError,
};

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, From, Serialize, AsRefStr, Display)]
pub enum Error {
    #[from]
    Format(FormatError),
    #[from]
    Authorize(AuthorizeError),
    #[from]
    Confirmation(ConfirmationError),
    #[from]
    Login(LoginError),
    #[from]
    Token(TokenError),
    #[from]
    Session(SessionError),
    #[from]
    Register(RegisterError),

    #[from]
    Security(SecurityError),
    #[from]
    Missing(MissingError),
    #[from]
    NotFound(NotFoundError),
    #[from]
    Matching(MatchingError),

    TokenExchange(String),
    Refresh(String),

    MissingStateParameter,
    MissingCodeParameter,

    #[from]
    #[serde(serialize_with = "serialize_crypto_error")]
    Crypro(lib_crypto::Error),

    #[from]
    #[serde(serialize_with = "serialize_reqwest_error")]
    Reqwest(reqwest::Error),

    #[from]
    #[serde(serialize_with = "serialize_io_error")]
    Id(std::io::Error),

    UnexpectedTokenType,
}

#[cfg(feature = "axum")]
impl axum_core::response::IntoResponse for Error {
    fn into_response(self) -> axum_core::response::Response {
        use std::sync::Arc;
        tracing::debug!("{:<12} - model::Error {self:?}", "INTO_RES");

        // Create a placeholder Axum reponse.
        let mut response = reqwest::StatusCode::INTERNAL_SERVER_ERROR.into_response();

        // Insert the Error into the reponse.
        response.extensions_mut().insert(Arc::new(self));

        response
    }
}

fn serialize_crypto_error<S>(
    error: &lib_crypto::Error,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(&error.to_string())
}

fn serialize_reqwest_error<S>(
    error: &reqwest::Error,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(&error.to_string())
}

fn serialize_io_error<S>(
    error: &std::io::Error,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(&error.to_string())
}

// region:    --- Error Boilerplate

impl std::error::Error for Error {}

// endregion: --- Error Boilerplate
