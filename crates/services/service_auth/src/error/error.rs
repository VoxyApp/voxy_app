//! Внутренняя таксономия ошибок.
//!
//! `#[from]`-граф над всеми доменными ошибками. `?` автоматически оборачивает.
//! Клиент никогда не видит `Error` напрямую — только через `IntoClientError`
//! в `mw_response_map`.

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use derive_more::From;

use super::OAuth2Error;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum Error {
    // ==================== ДОМЕННЫЕ ====================
    #[from]
    Auth(lib_auth::Error),

    #[from]
    Token(lib_token::Error),

    #[from]
    Crypto(lib_crypto::Error),

    #[from]
    Pwd(grapple_pwd::Error),

    #[from]
    Io(std::io::Error),

    // ==================== КОНТЕКСТ ====================
    #[from]
    CtxError(crate::ctx::CtxError),

    // ==================== OAUTH2 SPEC ====================
    #[from]
    OAuth2(OAuth2Error),

    // ==================== ВАЛИДАЦИЯ ====================
    #[from]
    Validation(validator::ValidationErrors),

    // ==================== ИНФРАСТРУКТУРА ====================
    #[from]
    Sqlx(sqlx::Error),

    #[from]
    Redis(grapple_db::redis::Error),

    // ==================== ВНУТРЕННИЕ ====================
    Internal(String),

    RenderError,
    TimeFormatError,
    ReqStampNotInReqExt,

    EncryptFailed,
    DecryptFailed,
    Serialization(String),
    Deserialization(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, fmt: &mut std::fmt::Formatter) -> core::fmt::Result {
        write!(fmt, "{self:?}")
    }
}

impl std::error::Error for Error {}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let mut response = StatusCode::INTERNAL_SERVER_ERROR.into_response();
        response.extensions_mut().insert(Arc::new(self));
        response
    }
}
