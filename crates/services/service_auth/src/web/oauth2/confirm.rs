//! `/authorize/confirm` — форма согласия (consent).
//!
//! Используется, когда `client.require_consent == true` и `prompt != none`.
//!
//! Flow:
//!
//! ```text
//! GET  /authorize/confirm?packed=...
//!     │
//!     ├── unpack + validate (exp, cookie, tenant, user)
//!     ├── показать форму: client_id, granted_perms, кнопки Approve/Deny
//!     └── POST /authorize/confirm
//!             │
//!             ├── unpack + validate
//!             ├── approved_perms = то, что юзер выбрал (или granted_perms)
//!             ├── with_consent(approved_perms, &new_secret)   ← ротирует cookie
//!             └── 302 /authorize/continue?packed=...
//! ```
//!
//! Пока не реализован UI — хендлер отдаёт простой JSON-описатель.
//! Клиент (или curl) может вызвать POST с `approved_perms`.

use std::sync::Arc;

use axum::{
    Extension,
    extract::{Query, State},
    response::{IntoResponse, Redirect},
};
use lib_protocol::{PermMask, identifiers::TenantId};
use serde::Deserialize;
use tower_cookies::Cookies;
use tracing::debug;

use crate::error::{Error, Result};
use crate::oauth2::{
    PackedAuthorizeState, StateSecret,
    expectations::{AuthorizeExpectations, AuthorizeUserExpectations},
};
use crate::services::OAuth2Service;
use crate::web::cookie;

/// Query для GET /authorize/confirm.
#[derive(Debug, Deserialize)]
pub struct ConfirmParams {
    pub packed: String,
}

/// Form для POST /authorize/confirm.
#[derive(Debug, Deserialize)]
pub struct ConfirmSubmit {
    pub packed: String,
    /// Биты, которые юзер одобрил. Если не указано — одобряем всё, что
    /// было в `granted_perms` (упрощённый UX).
    #[serde(default)]
    pub approved_perms: Option<PermMask>,
}

// =============================================================
// GET /authorize/confirm — показать форму (пока JSON)
// =============================================================

pub async fn confirm_form(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    Query(params): Query<ConfirmParams>,
) -> Result<impl IntoResponse> {
    debug!("confirm_form");

    let auth_state = PackedAuthorizeState::unpack(&params.packed, oauth2_service.crypto())?;
    let secret = cookie::get_auth_secret(&cookies)?;

    auth_state.validate(AuthorizeExpectations {
        tenant_id,
        secret: &secret,
    })?;

    let Some(user_id) = auth_state.user_id() else {
        // Нет user — на confirm делать нечего, отправляем логиниться.
        return Ok(Redirect::to(&format!("/login?packed={}", params.packed)));
    };

    auth_state.validate_with_user(AuthorizeUserExpectations {
        tenant_id,
        secret: &secret,
        user_id,
    })?;

    // Пока нет UI — отдаём JSON-описатель формы.
    // В проде тут Askama-шаблон с формой.
    // Ok("confirm")
    todo!()
}

// =============================================================
// POST /authorize/confirm — сабмит согласия
// =============================================================

pub async fn confirm_submit(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    axum::Form(form): axum::Form<ConfirmSubmit>,
) -> Result<impl IntoResponse> {
    debug!("confirm_submit");

    let auth_state = PackedAuthorizeState::unpack(&form.packed, oauth2_service.crypto())?;
    let secret = cookie::get_auth_secret(&cookies)?;

    // Полная проверка: exp, cookie, tenant, user.
    let Some(user_id) = auth_state.user_id() else {
        return Err(Error::Auth(
            lib_auth::errors::AuthorizeError::LoginRequired.into(),
        ));
    };

    auth_state.validate_with_user(AuthorizeUserExpectations {
        tenant_id,
        secret: &secret,
        user_id,
    })?;

    // Что юзер одобрил. Если не указано — берём `granted_perms` из state
    // (упрощённый UX: «одобрить всё»).
    let approved = form.approved_perms.unwrap_or(auth_state.granted_perms);

    // Пустое согласие — это отказ.
    if approved.is_empty() {
        return Err(Error::Auth(
            lib_auth::errors::ConfirmationError::ConsentDenied.into(),
        ));
    }

    // Ротируем cookie + фиксируем consent.
    let new_secret = StateSecret::try_rand()?;
    cookie::set_auth_secret(&cookies, &new_secret);

    let confirmed = auth_state.with_consent(approved, &new_secret)?;
    let packed = confirmed.pack(oauth2_service.crypto())?;

    Ok(Redirect::to(&format!(
        "/authorize/continue?packed={packed}"
    )))
}
