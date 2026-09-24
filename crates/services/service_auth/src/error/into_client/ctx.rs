use axum::http::StatusCode;

use crate::ctx::CtxError;
use crate::error::{ClientError, IntoClientError};

impl IntoClientError for CtxError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            CtxError::NoToken => (StatusCode::UNAUTHORIZED, ClientError::NO_AUTH),
            CtxError::InvalidToken => (StatusCode::UNAUTHORIZED, ClientError::TOKEN_MALFORMED),
            CtxError::Expired => (StatusCode::UNAUTHORIZED, ClientError::TOKEN_EXPIRED),
            CtxError::TenantNotFound => (StatusCode::NOT_FOUND, ClientError::TENANT_NOT_FOUND),
        }
    }
}
