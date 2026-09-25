//! `/authorize` — entry point of the OAuth 2.1 flow.
//!
//! Flow:
//!
//! ```text
//! GET /authorize?<AuthorizeFirstParams>
//!     │
//!     ├── no session / prompt=login  → 302 /login?packed=...
//!     │                                  │
//!     │                                  │ POST /login
//!     │                                  │   - validate user
//!     │                                  │   - with_user (rotate secret)
//!     │                                  │   - 302 /authorize/continue?packed=...
//!     │                                  ▼
//!     └── session present  →  /authorize/continue
//!                              │
//!                              ├── require_consent && !confirmed  → 302 /authorize/confirm
//!                              │                                      │
//!                              │                                      │ POST /authorize/confirm
//!                              │                                      │   - with_consent (rotate)
//!                              │                                      │   - 302 /authorize/continue
//!                              │                                      ▼
//!                              └── ok  →  issue_code  → 302 redirect_uri?code=...&state=...
//! ```

use std::sync::Arc;

use axum::{
    Extension, Router,
    extract::{Query, State},
    response::{IntoResponse, Redirect},
    routing::get,
};
use lib_auth::utils::UriBuilder;
use lib_protocol::identifiers::TenantId;
use tower_cookies::Cookies;
use tracing::{debug, warn};

use crate::services::OAuth2Service;
use crate::state::AppState;
use crate::web::cookie;
use crate::web::validate;
use crate::{Error, Result};
use crate::{ctx::Ctx, services::AuthorizeOutcome};
use crate::{
    oauth2::{AuthorizeContinueParams, AuthorizeFirstParams, PackedAuthorizeState, StateSecret},
    services::ContinueOutcome,
};

// =============================================================
// GET /authorize
// =============================================================

pub async fn first_authorize(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    ctx: Result<crate::web::middleware::CtxW>,
    Query(params): Query<AuthorizeFirstParams>,
) -> Result<impl IntoResponse> {
    debug!(?params, "first_authorize");

    // Валидация параметров
    let uri = params.redirect_uri.as_str()?;
    let mut errors = validator::ValidationErrors::new();
    validate::redirect_uri(&mut errors, uri);
    if !errors.is_empty() {
        return Err(Error::Validation(errors));
    }

    let ctx_opt = ctx.ok().map(|c| c.0);
    let outcome = oauth2_service
        .handle_authorize_first(params, tenant_id, ctx_opt, &cookies)
        .await?;

    match outcome {
        AuthorizeOutcome::RedirectToLogin { packed } => {
            Ok(Redirect::to(&format!("/login?packed={packed}")))
        }
        AuthorizeOutcome::RedirectToContinue { packed } => Ok(Redirect::to(&format!(
            "/authorize/continue?packed={packed}"
        ))),
    }
}

// =============================================================
// GET /authorize/continue
// =============================================================

pub async fn continue_authorize(
    State(state): State<AppState>,
    cookies: Cookies,
    Query(params): Query<AuthorizeContinueParams>,
) -> Result<impl IntoResponse> {
    debug!("continue_authorize");

    let outcome = state
        .oauth2
        .handle_continue(&params.packed, &cookies)
        .await?;

    match outcome {
        ContinueOutcome::RedirectToLogin { packed } => {
            Ok(Redirect::to(&format!("/login?packed={packed}")))
        }
        ContinueOutcome::RedirectToConfirm { packed } => {
            Ok(Redirect::to(&format!("/authorize/confirm?packed={packed}")))
        }
        ContinueOutcome::RedirectToClient {
            redirect_uri,
            code,
            state: client_state,
        } => {
            // Склейка URL без лишней аллокации
            let url = UriBuilder::new(redirect_uri.as_str()?)
                .with_code_str(&code)
                .with_state_str(&client_state)
                .build(true);
            Ok(Redirect::to(&url))
        }
    }
}
