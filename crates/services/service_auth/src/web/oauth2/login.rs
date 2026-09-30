//! `/login` — форма входа в OAuth 2.1 flow (htmx).
//!
//! Flow:
//!
//! ```text
//! GET  /login?packed=...
//!     │
//!     ├── unpack + validate (exp, cookie, tenant)
//!     ├── если user уже есть → 302 /authorize/continue?packed=...
//!     └── иначе показать форму (username + password)
//!
//! POST /login (Form, htmx)
//!     │
//!     ├── unpack + validate
//!     ├── UserService::validate_by_credentials
//!     │     ├── Ok  → HX-Redirect: /authorize/continue?packed=...   (204)
//!     │     └── Err → HTML-фрагмент формы с ошибкой                (200)
//!     ├── with_user (ротирует cookie)
//!     └── HX-Redirect на continue
//! ```

use std::sync::Arc;

use askama::Template;
use axum::{
    Extension, Form,
    extract::{Query, State},
    response::{Html, IntoResponse, Redirect, Response},
};
use lib_auth::utils::UriBuilder;
use lib_protocol::identifiers::TenantId;
use serde::Deserialize;
use tower_cookies::Cookies;
use tracing::debug;

use crate::oauth2::{
    LoginParams, PackedAuthorizeState, StateSecret, expectations::AuthorizeExpectations,
};
use crate::services::OAuth2Service;
use crate::web::cookie;
use crate::web::oauth2::htmx;
use crate::{
    error::{Error, Result},
    oauth2::AuthLevel,
};

// =============================================================
// Данные для шаблона
// =============================================================

/// Полная страница — отдаётся на `GET /login`.
/// Внутри `{% include "login_form.html" %}`.
#[derive(Template)]
#[template(path = "login.html")]
pub struct LoginTemplate {
    pub packed: String,
    pub username: Option<String>,
    pub error: Option<String>,
}

/// Фрагмент формы — то, что отдаём htmx на ошибке.
///
/// Отдельный шаблон, чтобы не тащить `<html><head><body>` в ответ.
/// `hx-swap="outerHTML"` заменит им всю форму целиком.
#[derive(Template)]
#[template(path = "login_form.html")]
pub struct LoginFormTemplate {
    pub packed: String,
    pub username: Option<String>,
    pub error: Option<String>,
}

// =============================================================
// Form
// =============================================================

#[derive(Debug, Deserialize)]
pub struct LoginForm {
    pub packed: String,
    pub username: String,
    pub password: String,
}

// =============================================================
// GET /login — показать форму
// =============================================================

pub async fn get_login(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    ctx: Result<crate::web::middleware::AuthorizeCtxW>,
    Query(params): Query<LoginParams>,
) -> Result<Response> {
    debug!("get_login");

    // 1. Unpack + cookie + tenant
    let auth_state = PackedAuthorizeState::unpack(&params.packed, oauth2_service.crypto())?;
    let secret = cookie::get_auth_secret(&cookies)?;

    auth_state.validate(AuthorizeExpectations {
        tenant_id,
        secret: &secret,
    })?;

    // 2. если tmp уже валиден — не показываем форму
    if let Ok(auth_ctx) = ctx {
        if auth_ctx.0.client_id() == auth_state.client_id() {
            let url = UriBuilder::new("/authorize/continue")
                .with_packed_str(&params.packed)
                .build(false);
            return Ok(Redirect::to(&url).into_response());
        }
    }

    // 3. Показать форму
    let tmpl = LoginTemplate {
        packed: params.packed,
        username: params.username,
        error: None,
    };

    Ok(Html(tmpl.render().map_err(|_| Error::RenderError)?).into_response())
}

// =============================================================
// POST /login — проверить credentials (htmx)
// =============================================================

pub async fn post_login(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    Form(form): Form<LoginForm>,
) -> Result<Response> {
    let auth_state = PackedAuthorizeState::unpack(&form.packed, oauth2_service.crypto())?;
    let secret = cookie::get_auth_secret(&cookies)?;

    auth_state.validate(AuthorizeExpectations {
        tenant_id,
        secret: &secret,
    })?;

    let user = match oauth2_service
        .users
        .validate_by_credentials(&form.username, form.password.as_bytes(), tenant_id)
        .await
    {
        Ok(u) => u,
        Err(e) => {
            tracing::warn!(error = ?e, username = %form.username, "login failed");
            let tmpl = LoginFormTemplate {
                packed: form.packed,
                username: Some(form.username),
                error: Some("Invalid username or password".into()),
            };
            return Ok(Html(tmpl.render().map_err(|_| Error::RenderError)?).into_response());
        }
    };

    // tmp выпускается один раз, дальше не меняется
    let tmp =
        oauth2_service
            .tokens
            .generate_tmp(Some(user.id), auth_state.client_id(), tenant_id)?;
    cookie::set_tmp_token(&cookies, tmp);

    // ставим step в AwaitingConsent (или AwaitingSecondFactor,
    // когда появятся вторые факторы). handle_continue сам решит,
    // нужен consent или сразу Ready.
    let mut auth_state = auth_state;
    auth_state.set_authenticated(AuthLevel::Password, None);

    // ротация auth_secret + packed
    let new_secret = StateSecret::try_rand()?;
    cookie::set_auth_secret(&cookies, &new_secret);
    auth_state.rotate_secret(&new_secret)?;

    let packed = auth_state.pack(oauth2_service.crypto())?;

    Ok(htmx::redirect(format!(
        "/authorize/continue?packed={packed}"
    )))
}
