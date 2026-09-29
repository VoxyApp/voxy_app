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
    Extension,
    extract::{Query, State},
    response::{IntoResponse, Redirect},
};
use lib_auth::utils::UriBuilder;
use lib_protocol::identifiers::TenantId;
use tower_cookies::Cookies;
use tracing::debug;

use crate::Result;
use crate::services::AuthorizeOutcome;
use crate::services::OAuth2Service;
use crate::state::AppState;
use crate::{
    oauth2::{AuthorizeContinueParams, AuthorizeFirstParams},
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
        AuthorizeOutcome::RedirectToClientError(err) => Ok(Redirect::to(&err.to_url()?)),
    }
}

// =============================================================
// GET /authorize/continue
// =============================================================

pub async fn continue_authorize(
    State(state): State<AppState>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    Query(params): Query<AuthorizeContinueParams>,
) -> Result<impl IntoResponse> {
    debug!("continue_authorize");

    let outcome = state
        .oauth2
        .handle_continue(&params.packed, tenant_id, &cookies)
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
            let url = UriBuilder::new(redirect_uri.as_str()?)
                .with_code_str(&code)
                .with_state_str(&client_state)
                .build(true);
            Ok(Redirect::to(&url))
        }
        ContinueOutcome::RedirectToClientError(err) => Ok(Redirect::to(&err.to_url()?)),
    }
}
