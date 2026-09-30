//! `/authorize/confirm` — форма согласия (consent).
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

use std::sync::Arc;

use askama::Template;
use axum::{
    Extension, Form,
    extract::{Query, State},
    response::{Html, IntoResponse, Redirect, Response},
};
use lib_auth::{errors::MatchingError, utils::UriBuilder};
use lib_protocol::{PermMask, identifiers::TenantId};
use serde::Deserialize;
use tower_cookies::Cookies;
use tracing::debug;

use crate::error::{Error, Result};
use crate::oauth2::{PackedAuthorizeState, StateSecret, expectations::AuthorizeExpectations};
use crate::services::OAuth2Service;
use crate::web::cookie;
use crate::web::oauth2::htmx;

// =============================================================
// Данные для шаблона
// =============================================================

/// Одно право для отображения в форме.
///
/// `value_hex` — готовая hex-строка (16 байт LE), которую шаблон положит
/// в `value=""` чекбокса. Так избегаем `1u128 << bit` в Askama
/// (не факт, что шаблонизатор умеет 128-битные числа).
#[derive(Debug)]
pub struct PermissionInfo {
    pub bit: u8,
    pub value_hex: String,
    pub name: &'static str,
    pub description: &'static str,
}

/// Полная страница — отдаётся на `GET /authorize/confirm`.
/// Внутри `{% include "confirm_form.html" %}`.
#[derive(Template)]
#[template(path = "confirm.html")]
pub struct ConfirmTemplate {
    pub client_id: String,
    pub packed: String,
    pub permissions: Vec<PermissionInfo>,
    pub error: Option<String>,
}

/// Фрагмент формы — то, что отдаём htmx на ошибке.
///
/// Отдельный шаблон, чтобы не тащить `<html><head><body>` в ответ.
/// `hx-swap="outerHTML"` заменит им всю форму целиком.
#[derive(Template)]
#[template(path = "confirm_form.html")]
pub struct ConfirmFormTemplate {
    pub client_id: String,
    pub packed: String,
    pub permissions: Vec<PermissionInfo>,
    pub error: Option<String>,
}

// =============================================================
// Query / Form
// =============================================================

/// Query для GET /authorize/confirm.
#[derive(Debug, Deserialize)]
pub struct ConfirmParams {
    pub packed: String,
}

/// Form для POST /authorize/confirm.
///
/// `approved_perms` приходит как hex-строка (16 байт LE) — её формирует
/// `collectPermsHex()` в шаблоне. `None` означает «одобрить всё, что
/// было в `granted_perms`» (упрощённый UX).
#[derive(Debug, Deserialize)]
pub struct ConfirmSubmit {
    pub packed: String,
    #[serde(default)]
    pub approved_perms: Option<String>,
    #[serde(default)]
    pub confirmed: bool,
}

// =============================================================
// GET /authorize/confirm — показать форму
// =============================================================

pub async fn confirm_form(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    ctx: Result<crate::web::middleware::AuthorizeCtxW>,
    Query(params): Query<ConfirmParams>,
) -> Result<Response> {
    debug!("confirm_form");

    let auth_state = PackedAuthorizeState::unpack(&params.packed, oauth2_service.crypto())?;
    let secret = cookie::get_auth_secret(&cookies)?;

    auth_state.validate(AuthorizeExpectations {
        tenant_id,
        secret: &secret,
    })?;

    let ctx = ctx
        .map_err(|_| Error::CtxError(crate::ctx::CtxError::NoToken))?
        .0;

    if ctx.user_id().is_none() {
        return Err(Error::CtxError(crate::ctx::CtxError::NoToken));
    }

    if ctx.client_id() != auth_state.client_id() {
        return Err(Error::Auth(MatchingError::ClientIdNotMatching.into()));
    }
    if ctx.tenant_id() != auth_state.tenant_id() {
        return Err(Error::Auth(MatchingError::TenantIdNotMatching.into()));
    }

    // step должен быть AwaitingConsent — иначе нечего показывать
    match auth_state.step {
        crate::oauth2::AuthStep::AwaitingConsent { .. } => {}
        _ => {
            let url = UriBuilder::new("/authorize/continue")
                .with_packed_str(&params.packed)
                .build(false);
            return Ok(Redirect::to(&url).into_response());
        }
    }

    let permissions = describe_perms(auth_state.granted_perms);

    let tmpl = ConfirmTemplate {
        client_id: auth_state.client_id().to_string(),
        packed: params.packed,
        permissions,
        error: None,
    };

    Ok(Html(tmpl.render().map_err(|_| Error::RenderError)?).into_response())
}

// =============================================================
// POST /authorize/confirm — сабмит согласия (htmx)
// =============================================================

pub async fn confirm_submit(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    ctx: Result<crate::web::middleware::AuthorizeCtxW>,
    Form(form): Form<ConfirmSubmit>,
) -> Result<Response> {
    debug!("confirm_submit confirmed={}", form.confirmed);

    let auth_state = PackedAuthorizeState::unpack(&form.packed, oauth2_service.crypto())?;
    let secret = cookie::get_auth_secret(&cookies)?;

    auth_state.validate(AuthorizeExpectations {
        tenant_id,
        secret: &secret,
    })?;

    let ctx = ctx
        .map_err(|_| Error::CtxError(crate::ctx::CtxError::NoToken))?
        .0;

    if ctx.user_id().is_none() {
        return Err(Error::CtxError(crate::ctx::CtxError::NoToken));
    }

    if ctx.client_id() != auth_state.client_id() {
        return Err(Error::Auth(MatchingError::ClientIdNotMatching.into()));
    }
    if ctx.tenant_id() != auth_state.tenant_id() {
        return Err(Error::Auth(MatchingError::TenantIdNotMatching.into()));
    }

    // step должен быть AwaitingConsent — иначе нештатная ситуация
    let auth_level = match auth_state.step {
        crate::oauth2::AuthStep::AwaitingConsent { auth_level } => auth_level,
        _ => {
            return Err(Error::Auth(
                lib_auth::errors::AuthorizeError::InvalidState.into(),
            ));
        }
    };

    if !form.confirmed {
        return Ok(htmx::redirect(oauth2_service.oidc_error_url(
            auth_state.redirect_uri.clone(),
            "access_denied",
            Some("The user denied the consent"),
            &auth_state.original_state(),
        )?));
    }

    let approved = match form.approved_perms.as_deref() {
        Some(hex) if !hex.is_empty() => match PermMask::from_hex(hex) {
            Ok(m) => m,
            Err(_) => {
                let tmpl = ConfirmFormTemplate {
                    client_id: auth_state.client_id().to_string(),
                    packed: form.packed,
                    permissions: describe_perms(auth_state.granted_perms),
                    error: Some("Invalid permissions format".into()),
                };
                return Ok(Html(tmpl.render().map_err(|_| Error::RenderError)?).into_response());
            }
        },
        _ => auth_state.granted_perms,
    };

    if approved.is_empty() {
        return Ok(htmx::redirect(oauth2_service.oidc_error_url(
            auth_state.redirect_uri.clone(),
            "access_denied",
            Some("The user denied all requested permissions"),
            &auth_state.original_state(),
        )?));
    }

    // переводим step в Ready + ротация
    let mut updated = auth_state;
    updated.granted_perms = approved;
    updated.is_confirmed = true;
    updated.step = crate::oauth2::AuthStep::Ready { auth_level };

    let new_secret = StateSecret::try_rand()?;
    cookie::set_auth_secret(&cookies, &new_secret);
    updated.rotate_secret(&new_secret)?;

    let packed = updated.pack(oauth2_service.crypto())?;

    Ok(htmx::redirect(format!(
        "/authorize/continue?packed={packed}"
    )))
}

// =============================================================
// Helpers
// =============================================================

/// Превратить `PermMask` в список прав для формы.
///
/// Пока — простой перебор битов без человекочитаемых имён.
/// Когда появится словарь прав — заменить здесь.
fn describe_perms(mask: PermMask) -> Vec<PermissionInfo> {
    let mut out = Vec::new();

    for bit in 0..128u8 {
        if !mask.has_bit(bit) {
            continue;
        }

        // Hex одного бита в LE 16 байт — то, что ждёт `collectPermsHex` в шаблоне.
        let value_hex = lib_crypto::hex::encode(PermMask(1u128 << bit).to_bytes());

        out.push(PermissionInfo {
            bit,
            value_hex,
            name: "permission",
            description: "Permission granted by this client",
        });
    }

    out
}
