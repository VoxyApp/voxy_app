use axum::{
    body::Body,
    extract::{Request, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
};
use lib_common::tenants::TenantCache;
use lib_protocol::identifiers::TenantId;
use tracing::debug;

pub async fn mw_tenant(
    State(tenants): State<TenantCache>,
    mut req: Request<Body>,
    next: Next,
) -> Response {
    debug!("{:<12} - mw_tenant", "MIDDLEWARE");

    let subdomain = req
        .headers()
        .get("X-Tenant-Id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let tenant = if subdomain.is_empty() || subdomain == "0" {
        TenantId::SERVICE
    } else {
        match tenants.get_by_subdomain(subdomain) {
            Some(t) => t,
            None => {
                debug!(subdomain, "tenant not found");
                return (StatusCode::NOT_FOUND, "Tenant not found").into_response();
            }
        }
    };

    req.extensions_mut().insert(tenant);
    next.run(req).await
}
