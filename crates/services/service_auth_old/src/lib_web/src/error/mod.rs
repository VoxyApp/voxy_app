use crate::{log::ClientError, middleware};
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use derive_more::From;
use serde::Serialize;
use serde_with::serde_as;
use std::sync::Arc;
use tracing::debug;

mod into_error;

pub type Result<T> = core::result::Result<T, Error>;

pub use into_error::IntoClientError;

#[serde_as]
#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[serde(tag = "type", content = "data")]
#[allow(unused)]
pub enum Error {
    #[from]
    CtxExt(middleware::mw_auth::CtxExtError),

    #[from]
    CtxError(crate::core::ctx::Error),

    #[from]
    OAuth2(lib_auth::Error),

    #[from]
    Pwd(grapple_pwd::Error),

    #[from]
    Token(lib_auth::token::Error),

    #[from]
    Redis(crate::core::db::redis::Error),

    #[from]
    Scylla(crate::core::db::scylla::Error),

    #[from]
    Validation(validator::ValidationErrors),

    RenderError,
    TimeFormatError,
    ReqStampNotInReqExt,

    DecryptFailed,
    EncryptFailed,
    InvalidBase64,
    Serialization(String),
    Deserialization(String),
}

impl Error {}

// region:    --- Axum IntoResponse
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        debug!("{:<12} - model::Error {self:?}", "INTO_RES");

        // Create a placeholder Axum reponse.
        let mut response = StatusCode::INTERNAL_SERVER_ERROR.into_response();

        // Insert the Error into the reponse.
        response.extensions_mut().insert(Arc::new(self));

        response
    }
}
// endregion: --- Axum IntoResponse

// region:    --- Error Boilerplate

impl core::fmt::Display for Error {
    fn fmt(&self, fmt: &mut core::fmt::Formatter) -> core::result::Result<(), core::fmt::Error> {
        write!(fmt, "{self:?}")
    }
}

impl std::error::Error for Error {}

// endregion: --- Error Boilerplate

// region:    --- Client Error

impl IntoClientError for Error {
    #[allow(unreachable_patterns)]
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            // ==================== КОНТЕКСТ И ТОКЕНЫ ====================
            Error::CtxError(_) => (StatusCode::UNAUTHORIZED, ClientError::NO_AUTH),
            Error::CtxExt(e) => e.client_status_and_error(),
            Error::Token(e) => e.client_status_and_error(),
            Error::Pwd(pwd) => pwd.client_status_and_error(),

            // ==================== ВАЛИДАЦИЯ ====================
            Error::Validation(e) => (
                StatusCode::BAD_REQUEST,
                ClientError::VALIDATION_FAIL {
                    errors: e.to_owned(),
                },
            ),

            // ==================== БАЗЫ ДАННЫХ ====================
            Error::Redis(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::SERVICE_ERROR,
            ),
            Error::Scylla(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::SERVICE_ERROR,
            ),

            // ==================== OAUTH2 ====================
            Error::OAuth2(oauth2) => oauth2.client_status_and_error(),

            // ==================== КРИПТОГРАФИЯ ====================
            Error::EncryptFailed => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),
            Error::DecryptFailed => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),
            Error::InvalidBase64 => (StatusCode::BAD_REQUEST, ClientError::INVALID_BASE64),

            // ==================== СЕРИАЛИЗАЦИЯ ====================
            Error::Serialization(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),
            Error::Deserialization(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),

            // ==================== ВНУТРЕННИЕ ОШИБКИ ====================
            Error::RenderError | Error::TimeFormatError | Error::ReqStampNotInReqExt => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),
        }
    }
}
