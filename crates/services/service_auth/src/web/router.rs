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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use lib_common::clients::ClientsCache;
    use lib_protocol::identifiers::{IdUuid, TenantId};
    use tower::ServiceExt;

    async fn app(pool: sqlx::PgPool) -> Router {
        let state = make_app_state(pool).await;
        build_router(state)
    }

    #[sqlx::test]
    async fn health_endpoint_ok(pool: sqlx::PgPool) {
        let app = app(pool).await;

        let res = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(res.status(), StatusCode::OK);
    }

    #[sqlx::test]
    async fn me_endpoint_without_token_returns_unauthorized(pool: sqlx::PgPool) {
        let app = app(pool).await;

        let res = app
            .oneshot(Request::builder().uri("/me").body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[sqlx::test]
    async fn unknown_path_returns_404(pool: sqlx::PgPool) {
        let app = app(pool).await;

        let res = app
            .oneshot(
                Request::builder()
                    .uri("/definitely-not-here")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[sqlx::test]
    async fn authorize_without_query_params_returns_error(pool: sqlx::PgPool) {
        let app = app(pool).await;

        let res = app
            .oneshot(
                Request::builder()
                    .uri("/authorize")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert!(res.status().is_client_error());
    }

    #[sqlx::test]
    async fn token_without_form_body_returns_error(pool: sqlx::PgPool) {
        let app = app(pool).await;

        let res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert!(res.status().is_client_error());
    }

    #[sqlx::test]
    async fn token_response_has_no_store_header(pool: sqlx::PgPool) {
        let app = app(pool).await;

        let res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        let cc = res
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok());

        assert_eq!(cc, Some("no-store"));
    }

    #[sqlx::test]
    async fn authorize_response_does_not_have_no_store_header(pool: sqlx::PgPool) {
        let app = app(pool).await;

        let res = app
            .oneshot(
                Request::builder()
                    .uri("/authorize")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        let cc = res
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok());

        assert_ne!(cc, Some("no-store"));
    }

    #[sqlx::test]
    async fn me_endpoint_with_valid_token_returns_ok(pool: sqlx::PgPool) {
        // Собираем AppState сами, чтобы знать ks и allowed_clients
        let state = make_app_state(pool).await;

        // Готовим client_id и кладём его в allow-list
        let client_id = lib_protocol::identifiers::ClientId::now_v7();
        let mut clients_cache = ClientsCache::default();
        clients_cache.add(TenantId::SERVICE, client_id);
        let state = crate::state::AppState {
            clients_cache,
            ..state
        };

        // Подписываем access-токен
        let payload = lib_token::payload::AccessPayload::now(
            3600,
            None,
            lib_protocol::identifiers::SessionId::now_v7(),
            client_id,
            lib_protocol::PermMask::none(),
            attrs(TenantId::SERVICE),
        );
        let token = state
            .ks
            .sign_token(crate::consts::key_id::ACCESS, payload)
            .unwrap()
            .to_base64();

        let app = build_router(state);

        let res = app
            .oneshot(
                Request::builder()
                    .uri("/me")
                    .header(header::AUTHORIZATION, format!("Bearer {}", token))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(res.status(), StatusCode::OK);
    }
}
