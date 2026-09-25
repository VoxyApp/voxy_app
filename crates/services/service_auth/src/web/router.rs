use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router, middleware};
use serde_json::json;
use tower_cookies::CookieManagerLayer;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;

use crate::service_config;
use crate::state::AppState;
use crate::web::middleware::{mw_ctx_resolver, mw_req_stamp_resolver, mw_response_map, mw_tenant};
use crate::web::{oauth2, routes_static};

pub fn build_router(state: AppState) -> Router {
    let tenants = state.tenants.clone();
    let cfg = service_config();
    let cors = CorsLayer::permissive();

    let service_routes = Router::new()
        .route("/me", get(me))
        .route("/health", get(health))
        .with_state(state.clone());

    Router::new()
        .merge(service_routes)
        .merge(oauth2::routes(state.clone()))
        .layer(middleware::map_response(mw_response_map))
        .layer(middleware::from_fn_with_state(state, mw_ctx_resolver))
        .layer(middleware::from_fn_with_state(tenants, mw_tenant))
        .layer(CookieManagerLayer::new())
        .layer(middleware::from_fn(mw_req_stamp_resolver))
        .layer(cors)
        .layer(CompressionLayer::new())
        .fallback_service(routes_static::serve_dir(&cfg.WEB_FOLDER))
}

async fn health(
    State(state): State<AppState>,
) -> crate::error::Result<impl axum::response::IntoResponse> {
    let db_ok = crate::db::ping(&state.db).await;

    Ok(Json(json!({
        "status": if db_ok { "healthy" } else { "unhealthy" },
        "service": "auth",
        "version": env!("CARGO_PKG_VERSION"),
        "checks": { "database": db_ok },
        "timestamp": chrono::Utc::now().to_rfc3339(),
    })))
}

async fn me(
    crate::web::middleware::CtxW(ctx): crate::web::middleware::CtxW,
) -> Json<serde_json::Value> {
    Json(json!({
        "user_id": ctx.user_id(),
        "client_id": ctx.client_id(),
        "session_id": ctx.session_id(),
        "tenant_id": ctx.tenant_id(),
        "perms": ctx.perms().to_hex(),
    }))
}
