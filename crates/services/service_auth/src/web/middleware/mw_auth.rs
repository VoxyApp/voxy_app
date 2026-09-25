//! `mw_ctx_resolver` — resolve `Ctx` from the access token.
//!
//! Вариант с `State<Arc<AllowedClients>>` (изначальная версия).

use axum::extract::State;
use axum::http::Request;
use axum::http::request::Parts;
use axum::{body::Body, extract::FromRequestParts, middleware::Next, response::Response};
use std::sync::Arc;
use tower_cookies::Cookies;
use tracing::debug;

use crate::ctx::{Ctx, CtxError};
use crate::error::{Error, Result};
use crate::web::AllowedClients;
use crate::web::TenantCache;
use crate::web::cookie;
use lib_token::keystore::KeyStore;
use lib_token::payload::Payload;

// =============================================================
// Middleware
// =============================================================

pub async fn mw_ctx_resolver(
    State(ks): State<Arc<KeyStore>>,
    State(allowed_clients): State<Arc<AllowedClients>>,
    State(tenants): State<TenantCache>,
    cookies: Cookies,
    req: Request<Body>,
    next: Next,
) -> Response {
    debug!("{:<12} - mw_ctx_resolve", "MIDDLEWARE");

    let (parts, body) = req.into_parts();

    // ==================== ВЕТКА 1: ТОКЕН ИЗ КУКИ ====================
    if let Some(token_cookie) = cookie::get_access_token(&cookies) {
        let token = token_cookie.value().to_string();
        debug!("TOKEN EXTRACTED FROM COOKIES");

        let ctx_ext_result = ctx_resolve_with_token(&ks, &allowed_clients, &tenants, &token).await;

        if ctx_ext_result.is_err() {
            cookie::remove_access_token(&cookies);
        }

        let mut req = Request::from_parts(parts, body);
        req.extensions_mut().insert(ctx_ext_result);
        return next.run(req).await;
    }

    // ==================== ВЕТКА 2: ТОКЕН ИЗ ЗАГОЛОВКА ====================
    if let Some(auth_header) = parts.headers.get(cookie::AUTH_HEADER) {
        if let Ok(auth_value) = auth_header.to_str() {
            if let Some(token) = auth_value
                .strip_prefix(cookie::BEARER_PREFIX)
                .map(str::trim)
            {
                debug!("TOKEN EXTRACTED FROM HEADERS");

                let ctx_ext_result =
                    ctx_resolve_with_token(&ks, &allowed_clients, &tenants, token).await;

                let mut req = Request::from_parts(parts, body);
                req.extensions_mut().insert(ctx_ext_result);
                return next.run(req).await;
            }
        }
    }

    // ==================== ТОКЕН НЕ НАЙДЕН ====================
    debug!("TOKEN NOT FOUND");

    let ctx_ext_result: CtxExtResult = Err(CtxError::NoToken);
    let mut req = Request::from_parts(parts, body);
    req.extensions_mut().insert(ctx_ext_result);
    next.run(req).await
}

async fn ctx_resolve_with_token(
    ks: &KeyStore,
    allowed_clients: &AllowedClients,
    tenants_cache: &TenantCache,
    token: &str,
) -> CtxExtResult {
    // 1. Парсим base64 → Token.
    let token = lib_token::Token::from_base64(token).map_err(|_| CtxError::InvalidToken)?;

    // 2. Verify signature + parse payload.
    let payload = ks
        .verify_token(&token)
        .map_err(|_| CtxError::InvalidToken)?;

    // 3. Только Access payload.
    let access = match payload {
        Payload::Access(p) => p,
        _ => return Err(CtxError::InvalidToken),
    };

    // 4. Client должен быть в allow-list.
    if !allowed_clients.is_allowed(&access.client_id) {
        return Err(CtxError::ClientNotAllowed);
    }

    // 5. Tenant должен быть в кэше (service — всегда разрешён).
    let tenant_id = access.attributes.tenant_id;
    if !tenant_id.is_service() && !tenants_cache.contains_id(&tenant_id) {
        debug!("tenant not found: {:?}", tenant_id);
        return Err(CtxError::TenantNotFound);
    }

    // 6. Собираем Ctx.
    Ok(CtxW(Ctx::from_access_payload(&access)))
}

// =============================================================
// Extractor
// =============================================================

#[derive(Debug, Clone)]
pub struct CtxW(pub Ctx);

impl<S: Send + Sync> FromRequestParts<S> for CtxW {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self> {
        parts
            .extensions
            .get::<CtxExtResult>()
            .ok_or(Error::CtxError(CtxError::NotInRequestExt))?
            .clone()
            .map_err(Error::CtxError)
    }
}

type CtxExtResult = core::result::Result<CtxW, CtxError>;
