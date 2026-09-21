use axum::{extract::State, response::IntoResponse, Json};
use grapple_utils::cuuid::uuid::Uuid;
use lib_web::auth::TokenType;
use lib_web::protocol::identifiers::{SessionId, TokenId, UserId};
use lib_web::protocol::PermMask;
use lib_web::validate::Validated;
use lib_web::Result;
use lib_web::{core::mm::ModelManager, protocol::identifiers::ClientId};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, warn};
use validator::Validate;

// TODO: вынести Introspect в lib_oauth
#[derive(Deserialize, Validate)]
pub struct IntrospectRequest {
    #[validate(length(
        min = 10,
        max = 500,
        message = "Token must be between 10 and 500 characters"
    ))]
    pub token: String,
}

#[derive(Serialize, Default)]
pub struct IntrospectResponse {
    pub active: bool,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub perms: Option<PermMask>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<ClientId>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_type: Option<TokenType>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub exp: Option<i64>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub iat: Option<i64>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub nbf: Option<i64>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub: Option<UserId>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub aud: Option<ClientId>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub iss: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub jti: Option<TokenId>,
}

pub async fn api_post_introspect_handler(
    State(mm): State<Arc<ModelManager>>,
    Validated(Json(req)): Validated<Json<IntrospectRequest>>,
) -> Result<impl IntoResponse> {
    debug!("{:<12} - api_post_introspect_handler", "HANDLER");

    warn!("api_post_introspect_handler not complete");

    let res = IntrospectResponse::default();

    Ok(Json(res))
}
