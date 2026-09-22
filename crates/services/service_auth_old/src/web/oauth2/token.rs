use crate::state::AuthState;
use axum::{extract::State, response::IntoResponse, Extension, Form, Json};
use lib_web::{
    auth::{errors::MissingError, token::TokenRequest, GrantType},
    protocol::identifiers::TenantId,
    validate::Validated,
    Error, Result,
};
use tracing::debug;

// web/oauth2/token/mod.rs - после рефакторинга
pub async fn api_post_token_handler(
    Extension(tenant_id): Extension<TenantId>,
    State(state): State<AuthState>,
    Validated(Form(req)): Validated<Form<TokenRequest>>,
) -> Result<impl IntoResponse> {
    debug!(
        "Token request - grant_type: {:?}, tenant_id: {:?}",
        req.grant_type, tenant_id
    );

    let response = match req.grant_type {
        GrantType::AuthorizationCode => {
            let code = req
                .code
                .ok_or_else(|| Error::OAuth2(MissingError::Code.into()))?;

            state
                .oauth2_service
                .handle_authorization_code(&code, req.client_id, req.code_verifier, tenant_id)
                .await?
        }

        GrantType::RefreshToken => {
            let refresh_token = req
                .refresh_token
                .ok_or_else(|| Error::OAuth2(MissingError::RefreshToken.into()))?;

            state
                .oauth2_service
                .handle_refresh_token(&refresh_token, req.client_id, tenant_id)
                .await?
        }

        GrantType::ClientCredentials => {
            let client_secret = req
                .client_secret
                .ok_or_else(|| Error::OAuth2(MissingError::ClientSecret.into()))?;

            state
                .oauth2_service
                .handle_client_credentials(req.client_id, client_secret, tenant_id)
                .await?
        }
    };

    Ok(Json(response))
}
