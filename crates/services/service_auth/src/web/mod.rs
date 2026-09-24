use crate::state::AppState;
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;

pub mod allowed_clients;
pub mod cookie;
pub mod handlers;
pub mod middleware;
pub mod tenants;

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .with_state(state)
}

async fn health(State(state): State<AppState>) -> Json<serde_json::Value> {
    let db_ok = crate::db::ping(&state.db()).await;
    let status = if db_ok { "healthy" } else { "unhealthy" };

    Json(json!({
        "status": status,
        "service": "auth",
        "version": env!("CARGO_PKG_VERSION"),
        "checks": { "database": db_ok },
        "timestamp": chrono::Utc::now().to_rfc3339()
    }))
}
