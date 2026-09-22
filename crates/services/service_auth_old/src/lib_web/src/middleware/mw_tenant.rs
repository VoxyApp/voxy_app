use axum::{
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use lib_protocol::identifiers::TenantId;
use tracing::debug;

use crate::oauth2::tenants::TenantCache;

pub async fn tenant_middleware(
    State(cache): State<TenantCache>,
    mut req: Request,
    next: Next,
) -> Response {
    // Извлекаем tenant из header (добавлен nginx)
    let tenant_str = req
        .headers()
        .get("X-Tenant-Id")
        .and_then(|v| v.to_str().ok());

    let tenant = match tenant_str {
        None => {
            debug!("No X-Tenant-Id header, using platform tenant");
            TenantId::SERVICE
        }
        Some("0") => {
            debug!("X-Tenant-Id: 0, using platform tenant");
            TenantId::SERVICE
        }
        Some(subdomain) => match cache.get_by_subdomain(subdomain).await {
            Some(tenant) => {
                debug!("Resolved tenant: {} -> {:?}", subdomain, tenant);
                tenant
            }
            None => {
                debug!("Tenant not found: {}", subdomain);
                return Response::builder()
                    .status(404)
                    .body(format!("Tenant '{}' not found", subdomain).into())
                    .unwrap();
            }
        },
    };

    // Добавляем tenant в extensions
    req.extensions_mut().insert(tenant);

    next.run(req).await
}
