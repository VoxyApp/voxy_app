use std::sync::Arc;

use crate::error::Result;
use crate::oauth2::expectations::AuthorizeExpectations;
use crate::oauth2::{LoginParams, PackedAuthorizeState};
use crate::services::OAuth2Service;
use crate::web::cookie;
use axum::Extension;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use lib_protocol::identifiers::TenantId;
use tower_cookies::Cookies;

pub async fn login(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    _headers: axum::http::HeaderMap,
    Query(params): Query<LoginParams>,
) -> Result<impl IntoResponse> {
    let crypto = oauth2_service.crypto();

    // 1. Unpack + все проверки одним вызовом.
    let auth_state = PackedAuthorizeState::unpack(&params.packed, crypto)?;
    let secret = cookie::get_auth_secret(&cookies)?;

    auth_state.validate(AuthorizeExpectations {
        tenant_id,
        secret: &secret,
    })?;

    Ok("login")
}
