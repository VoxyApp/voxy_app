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

    // 4. Tenant должен быть в кэше (service — всегда разрешён).
    let tenant_id = access.attributes.tenant_id;
    if !tenant_id.is_service() && !tenants_cache.contains_id(&tenant_id) {
        debug!("tenant not found: {:?}", tenant_id);
        return Err(CtxError::TenantNotFound);
    }

    // 5. Client должен быть в allow-list.
    if !allowed_clients.is_allowed(tenant_id, access.client_id) {
        return Err(CtxError::ClientNotAllowed);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::*;
    use lib_protocol::{
        PermMask,
        identifiers::{ClientId, IdUuid, SessionId, TenantId},
    };
    use lib_token::payload::{AccessPayload, RefreshPayload};
    use std::sync::Arc;

    async fn access_token(ks: &KeyStore, client_id: ClientId, tenant_id: TenantId) -> String {
        let payload = AccessPayload::now(
            3600,
            None,
            SessionId::now_v7(),
            client_id,
            PermMask::none(),
            attrs(tenant_id),
        );
        ks.sign_token(crate::consts::key_id::ACCESS, payload)
            .unwrap()
            .to_base64()
    }

    fn allowed_with(
        clients: impl IntoIterator<Item = (TenantId, ClientId)>,
    ) -> Arc<AllowedClients> {
        Arc::new(AllowedClients::new(clients.into_iter().collect()))
    }

    fn tenants_with(ids: impl IntoIterator<Item = TenantId>) -> TenantCache {
        let cache = TenantCache::new();
        for id in ids {
            cache.insert(format!("t{}", id.as_u32()), id);
        }
        cache
    }

    #[tokio::test]
    async fn valid_token_resolves_ctx() {
        let ks = make_keystore().await;
        let client_id = ClientId::now_v7();
        let tenant_id = TenantId::SERVICE;
        let token = access_token(&ks, client_id, TenantId::SERVICE).await;

        let allowed = allowed_with([(tenant_id, client_id)]);
        let tenants = TenantCache::new();

        let ctx = ctx_resolve_with_token(&ks, &allowed, &tenants, &token)
            .await
            .unwrap();
        assert_eq!(ctx.0.client_id(), client_id);
    }

    #[tokio::test]
    async fn malformed_token_returns_invalid() {
        let ks = make_keystore().await;
        let allowed = allowed_with([]);
        let tenants = TenantCache::new();

        let err = ctx_resolve_with_token(&ks, &allowed, &tenants, "not-a-token")
            .await
            .unwrap_err();
        assert!(matches!(err, CtxError::InvalidToken));
    }

    #[tokio::test]
    async fn token_for_unknown_client_rejected() {
        let ks = make_keystore().await;
        let client_id = ClientId::now_v7();
        let token = access_token(&ks, client_id, TenantId::SERVICE).await;

        let allowed = allowed_with([]);
        let tenants = TenantCache::new();

        let err = ctx_resolve_with_token(&ks, &allowed, &tenants, &token)
            .await
            .unwrap_err();
        assert!(matches!(err, CtxError::ClientNotAllowed));
    }

    #[tokio::test]
    async fn token_with_unknown_tenant_rejected() {
        let ks = make_keystore().await;
        let client_id = ClientId::now_v7();
        let tenant_id = TenantId::new(42);
        let token = access_token(&ks, client_id, tenant_id).await;

        let allowed = allowed_with([(tenant_id, client_id)]);
        let tenants = TenantCache::new();

        let err = ctx_resolve_with_token(&ks, &allowed, &tenants, &token)
            .await
            .unwrap_err();
        assert!(matches!(err, CtxError::TenantNotFound));
    }

    #[tokio::test]
    async fn token_with_known_tenant_resolves() {
        let ks = make_keystore().await;
        let client_id = ClientId::now_v7();
        let tenant_id = TenantId::new(42);
        let token = access_token(&ks, client_id, tenant_id).await;

        let allowed = allowed_with([(tenant_id, client_id)]);
        let tenants = tenants_with([tenant_id]);

        let ctx = ctx_resolve_with_token(&ks, &allowed, &tenants, &token)
            .await
            .unwrap();
        assert_eq!(ctx.0.tenant_id(), tenant_id);
    }

    #[tokio::test]
    async fn token_with_tampered_signature_rejected() {
        let ks = make_keystore().await;
        let client_id = ClientId::now_v7();
        let tenant_id = TenantId::new(42);
        let token = access_token(&ks, client_id, TenantId::SERVICE).await;

        let mut chars: Vec<char> = token.chars().collect();
        let last = chars.len() - 1;
        chars[last] = if chars[last] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();

        let allowed = allowed_with([(tenant_id, client_id)]);
        let tenants = TenantCache::new();

        let err = ctx_resolve_with_token(&ks, &allowed, &tenants, &tampered)
            .await
            .unwrap_err();
        assert!(matches!(err, CtxError::InvalidToken));
    }

    #[tokio::test]
    async fn refresh_token_not_accepted_as_access() {
        let ks = make_keystore().await;
        let client_id = ClientId::now_v7();
        let session_id = SessionId::now_v7();
        let secret = make_session_secret();
        let tenant_id = TenantId::new(42);

        let payload = RefreshPayload::new(
            3600,
            None,
            session_id,
            client_id,
            TenantId::SERVICE,
            secret.as_bytes(),
        );
        let token = ks
            .sign_token(crate::consts::key_id::REFRESH, payload)
            .unwrap()
            .to_base64();

        let allowed = allowed_with([(tenant_id, client_id)]);
        let tenants = TenantCache::new();

        let err = ctx_resolve_with_token(&ks, &allowed, &tenants, &token)
            .await
            .unwrap_err();
        assert!(matches!(err, CtxError::InvalidToken));
    }

    #[tokio::test]
    async fn service_tenant_bypasses_cache_check() {
        let ks = make_keystore().await;
        let client_id = ClientId::now_v7();
        // TenantId::SERVICE == 0 — всегда разрешён, даже если кэш пуст
        let token = access_token(&ks, client_id, TenantId::SERVICE).await;

        let allowed = allowed_with([(TenantId::SERVICE, client_id)]);
        let tenants = TenantCache::new(); // пустой

        let ctx = ctx_resolve_with_token(&ks, &allowed, &tenants, &token)
            .await
            .unwrap();
        assert_eq!(ctx.0.tenant_id(), TenantId::SERVICE);
    }
}
