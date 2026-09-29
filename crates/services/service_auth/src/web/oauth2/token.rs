use std::sync::Arc;

use crate::error::{Error, OAuth2Error, Result};
use crate::services::OAuth2Service;
use axum::extract::State;
use axum::{Extension, Form, Json};
use lib_auth::{
    GrantType,
    token::{TokenRequest, TokenResponse},
};
use lib_protocol::identifiers::TenantId;
use tracing::debug;

pub async fn token(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    headers: axum::http::HeaderMap,
    Form(req): Form<TokenRequest>,
) -> std::result::Result<Json<TokenResponse>, OAuth2Error> {
    debug!(grant_type = ?req.grant_type, "token");

    let secret_bytes: Option<&[u8]> = req.client_secret.as_ref().map(|s| s.as_ref());

    let resp = match req.grant_type {
        GrantType::AuthorizationCode => {
            let code = req.code.ok_or(OAuth2Error::InvalidRequest {
                field: Some("code"),
            })?;
            let verifier = req.code_verifier.ok_or(OAuth2Error::InvalidRequest {
                field: Some("code_verifier"),
            })?;

            oauth2_service
                .handle_authorization_code(&code, req.client_id, secret_bytes, verifier, tenant_id)
                .await
                .map_err(token_err_to_oauth2)?
        }

        GrantType::RefreshToken => {
            let rt = req.refresh_token.ok_or(OAuth2Error::InvalidRequest {
                field: Some("refresh_token"),
            })?;

            oauth2_service
                .handle_refresh_token(&rt, req.client_id, secret_bytes, tenant_id)
                .await
                .map_err(token_err_to_oauth2)?
        }

        GrantType::ClientCredentials => {
            let secret = req.client_secret.ok_or(OAuth2Error::InvalidRequest {
                field: Some("client_secret"),
            })?;

            oauth2_service
                .handle_client_credentials(req.client_id, &secret, tenant_id)
                .await
                .map_err(token_err_to_oauth2)?
        }
    };

    Ok(Json(resp))
}

/// Конвертирует внутреннюю ошибку в OAuth2-формат (RFC 6749 §5.2).
///
/// Используется только эндпоинтом `/token`. Все остальные эндпоинты
/// отдают `ClientError` через `mw_response_map`.
fn token_err_to_oauth2(e: Error) -> OAuth2Error {
    use lib_auth::Error as AuthError;

    match e {
        // Токен-специфичные ошибки — самый частый случай
        Error::Auth(AuthError::Token(t)) => t.into(),

        // Логин/деактивация/удаление юзера — invalid_grant
        Error::Auth(AuthError::Login(_)) => OAuth2Error::InvalidGrant,

        // Несовпадение tenant/client/user — invalid_request
        Error::Auth(AuthError::Matching(_)) => OAuth2Error::InvalidRequest { field: None },

        // Format — invalid_request
        Error::Auth(AuthError::Format(_)) => OAuth2Error::InvalidRequest { field: None },

        // Session errors — invalid_grant (revoked/expired/compromised)
        Error::Auth(AuthError::Session(_)) => OAuth2Error::InvalidGrant,

        // NotFound — client_not_found, значит invalid_client
        Error::Auth(AuthError::NotFound(_)) => OAuth2Error::InvalidClient,

        // Явные OAuth2-ошибки
        Error::OAuth2(e) => e,

        // Внутренние — не палим, отдаём invalid_request
        // (в логах mw_response_map уже записал полный Debug)
        _ => OAuth2Error::InvalidRequest { field: None },
    }
}

// todo: вынести в middleware
fn extract_client_ip(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .map(String::from)
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .map(String::from)
        })
}
