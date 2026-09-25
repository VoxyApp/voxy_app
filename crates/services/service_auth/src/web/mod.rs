use crate::state::AppState;
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;

pub mod allowed_clients;
pub mod cookie;
pub mod handlers;
pub mod init;
pub mod log;
pub mod middleware;
pub mod passwords;
pub mod router;
pub mod routes_static;
pub mod tenants;
pub mod validate;

pub use allowed_clients::AllowedClients;
pub use router::build_router;
pub use tenants::TenantCache;
