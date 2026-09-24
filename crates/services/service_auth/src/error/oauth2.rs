//! OAuth2-specific error codes (RFC 6749 §5.2 + RFC 7636 PKCE).
//!
//! Используется только эндпоинтом `/token`. Все остальные эндпоинты
//! отдают `ClientError` через `mw_response_map`.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use lib_auth::errors::TokenError;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuth2Error {
    InvalidRequest { field: Option<&'static str> },
    InvalidClient,
    InvalidGrant,
    UnauthorizedClient,
    UnsupportedGrantType,
    InvalidScope,
}

impl OAuth2Error {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidRequest { .. } => "invalid_request",
            Self::InvalidClient => "invalid_client",
            Self::InvalidGrant => "invalid_grant",
            Self::UnauthorizedClient => "unauthorized_client",
            Self::UnsupportedGrantType => "unsupported_grant_type",
            Self::InvalidScope => "invalid_scope",
        }
    }
}

#[derive(Serialize)]
struct OAuth2ErrorBody {
    error: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_description: Option<&'static str>,
}

impl IntoResponse for OAuth2Error {
    fn into_response(self) -> Response {
        let body = OAuth2ErrorBody {
            error: self.code(),
            error_description: None,
        };

        (StatusCode::BAD_REQUEST, Json(body)).into_response()
    }
}

impl From<TokenError> for OAuth2Error {
    fn from(e: TokenError) -> Self {
        match e {
            TokenError::InvalidCode
            | TokenError::CodeExpired
            | TokenError::InvalidRefreshToken
            | TokenError::RefreshTokenExpired
            | TokenError::RefreshTokenRevoked
            | TokenError::InvalidVerifier
            | TokenError::InvalidCodeVerifier
            | TokenError::StateExpired => Self::InvalidGrant,

            TokenError::ClientNotFound
            | TokenError::ClientDeactivated
            | TokenError::ClientSecretNotSet => Self::InvalidClient,

            TokenError::ClientNotPrivate => Self::UnauthorizedClient,

            TokenError::UserDeactivated | TokenError::UserDeleted => Self::InvalidGrant,
        }
    }
}
