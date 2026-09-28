use std::sync::Arc;

use crate::error::{Error, OAuth2Error, Result};
use crate::oauth2::{LoginParams, PackedAuthorizeState};
use crate::services::OAuth2Service;
use crate::web::cookie;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use axum::{Extension, Form, Json};
use lib_auth::errors::MissingError;
use lib_auth::{CodeVerifier, GrantType};
use lib_protocol::identifiers::TenantId;
use tower_cookies::Cookies;
use tracing::debug;

pub async fn login(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    headers: axum::http::HeaderMap,
    Query(params): Query<LoginParams>,
) -> Result<impl IntoResponse> {
    dbg!(&params);

    let crypto = oauth2_service.crypto();

    // 1. Unpack + verify secret
    let auth_state = PackedAuthorizeState::unpack(&params.packed, crypto)?;
    let secret = cookie::get_auth_secret(&cookies)?;
    auth_state.check(&secret)?;

    // dbg!(&auth_state);

    Ok("login")
}
