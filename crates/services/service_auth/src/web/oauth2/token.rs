use std::sync::Arc;

use crate::error::{Error, OAuth2Error, Result};
use crate::services::OAuth2Service;
use axum::extract::State;
use axum::{Extension, Form, Json};
use lib_auth::errors::MissingError;
use lib_auth::{
    CodeVerifier, GrantType,
    token::{TokenRequest, TokenResponse},
};
use lib_protocol::identifiers::TenantId;
use tracing::debug;

pub async fn token(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    headers: axum::http::HeaderMap,
    Form(req): Form<TokenRequest>,
) -> Result<Json<TokenResponse>> {
    debug!(grant_type = ?req.grant_type, "token");

    // IP и UA — опционально, для session logging
    let ip = extract_client_ip(&headers);
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(String::from);

    let secret_bytes: Option<&[u8]> = req.client_secret.as_ref().map(|s| s.as_ref());

    let resp = match req.grant_type {
        GrantType::AuthorizationCode => {
            let code = req.code.ok_or_else(|| {
                Error::OAuth2(OAuth2Error::InvalidRequest {
                    field: Some("code"),
                })
            })?;
            let verifier = req.code_verifier.ok_or_else(|| {
                Error::OAuth2(OAuth2Error::InvalidRequest {
                    field: Some("code_verifier"),
                })
            })?;

            oauth2_service
                .handle_authorization_code(
                    &code,
                    req.client_id,
                    secret_bytes,
                    verifier,
                    tenant_id,
                    ip,
                    user_agent,
                )
                .await?
        }

        GrantType::RefreshToken => {
            let rt = req.refresh_token.ok_or_else(|| {
                Error::OAuth2(OAuth2Error::InvalidRequest {
                    field: Some("refresh_token"),
                })
            })?;

            oauth2_service
                .handle_refresh_token(&rt, req.client_id, secret_bytes, tenant_id, ip, user_agent)
                .await?
        }

        GrantType::ClientCredentials => {
            let secret = req.client_secret.ok_or_else(|| {
                Error::OAuth2(OAuth2Error::InvalidRequest {
                    field: Some("client_secret"),
                })
            })?;

            oauth2_service
                .handle_client_credentials(req.client_id, &secret, tenant_id, ip, user_agent)
                .await?
        }
    };

    Ok(Json(resp))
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
