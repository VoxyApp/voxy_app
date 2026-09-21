mod authorize;
// mod introspect;
mod login;
// mod register;
// mod session;
mod token;
mod utils;

use axum::response::IntoResponse;
use axum::routing::get;
use axum::Json;
use axum::{routing::post, Router};
use lib_web::middleware::mw_auth::CtxW;
use serde_json::json;

use crate::state::AuthState;

pub fn routes(state: AuthState) -> Router {
    Router::new()
        .route("/check_access", get(check_access))
        // ==================== AUTHORIZE ====================
        .route("/authorize", get(authorize::first_authorize))
        .route("/authorize/continue", get(authorize::continue_authorize))
        .route("/authorize/confirm", get(authorize::get_confirm_form))
        .route("/authorize/confirm", post(authorize::post_confirm_handler))
        // ==================== LOGIN ====================
        .route("/login", get(login::api_get_login_form))
        .route("/login", post(login::api_post_login_handler))
        // ==================== TOKEN ====================
        .route("/token", post(token::api_post_token_handler))
        // ==================== INTROSPECT ====================
        // .route(
        // "/introspect",
        // post(introspect::api_post_introspect_handler),
        // )
        // ==================== REGISTER (опционально) ====================
        // .route("/register", get(register::api_get_register_form))
        // .route("/register", post(register::api_post_register_handler))
        .with_state(state.clone())
    // .nest("/session", session::routes(state))
}

async fn check_access(CtxW(ctx): CtxW) -> lib_web::Result<impl IntoResponse> {
    Ok(Json(json!({
        "has_access": true,
        "user_id": ctx.user_id(),
        "client_id": ctx.client_id(),
        "perms": ctx.perms(),
        "session_id": ctx.session_id(),
        "timestamp": chrono::Utc::now().to_rfc3339()
    })))
}
