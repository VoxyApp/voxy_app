use crate::core::ctx::Ctx;
use crate::core::mm::ModelManager;
use crate::oauth2::tenants::TenantCache;
use crate::utils::cookie;
use crate::{Error, Result};
use axum::extract::State;
use axum::http::request::Parts;
use axum::{
    body::Body, extract::FromRequestParts, http::Request, middleware::Next, response::Response,
};
use grapple_db::redis::macros::FromRedisValue;
use grapple_db::redis::{self, RedisModel};
use lib_auth::token::keystore::KeyStore;
use lib_auth::token::payload::Payload;
use lib_protocol::identifiers::ClientId;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;
use tower_cookies::Cookies;
use tracing::debug;

#[allow(unused)]
pub async fn mw_ctx_require(ctx: Result<CtxW>, req: Request<Body>, next: Next) -> Result<Response> {
    debug!("{:<12} - mw_ctx_require - {ctx:?}", "MIDDLEWARE");

    ctx?;

    Ok(next.run(req).await)
}

pub async fn mw_ctx_resolver(
    State(mm): State<Arc<ModelManager>>,
    State(ks): State<Arc<KeyStore>>,
    State(tenants): State<TenantCache>,
    cookies: Cookies,
    req: Request<Body>,
    next: Next,
) -> Response {
    debug!("{:<12} - mw_ctx_resolve", "MIDDLEWARE");

    let (parts, body) = req.into_parts();

    // ==================== ВЕТКА 1: ТОКЕН ИЗ КУКИ ====================
    if let Some(token_cookie) = cookie::get_access_token(&cookies) {
        let token = token_cookie.value();
        debug!("TOKEN EXTRACTED FROM COOKIES");

        let ctx_ext_result = ctx_resolve_with_token(&mm, &ks, &tenants, token).await;

        if ctx_ext_result.is_err() && !matches!(ctx_ext_result, Err(CtxExtError::TokenNotFound)) {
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

                let ctx_ext_result = ctx_resolve_with_token(&mm, &ks, &tenants, token).await;

                // Для токена из заголовка не удаляем куку

                let mut req = Request::from_parts(parts, body);
                req.extensions_mut().insert(ctx_ext_result);
                return next.run(req).await;
            }
        }
    }

    // ==================== ТОКЕН НЕ НАЙДЕН ====================
    debug!("TOKEN NOT FOUND");

    let ctx_ext_result: CtxExtResult = Err(CtxExtError::TokenNotFound);
    let mut req = Request::from_parts(parts, body);
    req.extensions_mut().insert(ctx_ext_result);
    next.run(req).await
}

async fn ctx_resolve_with_token(
    mm: &ModelManager,
    ks: &KeyStore,
    tenants_cache: &TenantCache,
    token: &str,
) -> CtxExtResult {
    let redis = mm.redis_unwrap();
    let allowed_clients: AllowedClients = redis
        .get("allowed_clients")
        .await
        .map_err(|_| CtxExtError::LoadAllowedClientsFailed)?
        .ok_or(CtxExtError::AllowedClientsNotInitialized)?;

    let token = lib_auth::token::Token::from_base64(token)
        .map_err(|_| CtxExtError::TokenValidationFailed)?;

    let payload = ks
        .verify_token(&token)
        .map_err(|_| CtxExtError::TokenValidationFailed)?;

    let builder = match payload {
        Payload::Access(access_payload) => {
            if !allowed_clients.is_allowed(&access_payload.client_id) {
                return Err(CtxExtError::ClientIdNotAllowed);
            }

            let tenant_id = access_payload.tenant();

            // Проверяем, что tenant существует
            if tenant_id.is_service() {
                debug!("Platform tenant, skipping cache check");
            } else {
                // Проверяем существование tenant
                if !tenants_cache.contains_id(&tenant_id).await {
                    debug!("Tenant not found: {:?}", tenant_id);
                    return Err(CtxExtError::TenantNotFound);
                }
            }

            let mut builder = Ctx::builder()
                .client_id(access_payload.client_id)
                .session_id(access_payload.session_id)
                .attributes(access_payload.attributes)
                .perms(access_payload.perm_mask);

            if let Some(user_id) = access_payload.user_id {
                builder = builder.user_id(user_id);
            }

            builder
        }
        _ => return Err(CtxExtError::TokenValidationFailed),
    };

    builder
        .build()
        .map(CtxW)
        .map_err(|ex| CtxExtError::CtxCreateFail(ex.to_string()))
}

// region:    --- Ctx Extractor

#[derive(Debug, Clone)]
pub struct CtxW(pub Ctx);

impl<S: Send + Sync> FromRequestParts<S> for CtxW {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self> {
        debug!("{:<12} - Ctx", "EXTRACTOR");

        parts
            .extensions
            .get::<CtxExtResult>()
            .ok_or(Error::CtxExt(CtxExtError::CtxNotInRequestExt))?
            .clone()
            .map_err(Error::CtxExt)
    }
}

// endregion: --- Ctx Extractor

// region:    --- Ctx Extractor Result/Error

type CtxExtResult = core::result::Result<CtxW, CtxExtError>;

#[allow(unused)]
#[derive(Clone, Serialize, Debug)]
pub enum CtxExtError {
    TokenNotFound,
    TokenValidationFailed,
    LoadAllowedClientsFailed,
    AllowedClientsNotInitialized,
    InsufficientPermissions,
    SubInvalidFormat,
    ClientIdInvalidFormat,
    UserIdInvalidFormat,
    SessionIdInvalidFormat,
    SessionIdRequired,
    TempTokenHasSessionId,
    UserNotFound,
    FailValidate,
    CannotSetTokenCookie,
    CtxNotInRequestExt,
    CtxCreateFail(String),
    ClientIdNotAllowed,
    TenantNotFound,
}

// endregion: --- Ctx Extractor Result/Error

// region:    --- Allowed Clients
#[derive(Debug, Serialize, Deserialize, FromRedisValue)]
pub struct AllowedClients {
    clients: HashSet<ClientId>,
}

impl AllowedClients {
    pub fn new(clients: HashSet<ClientId>) -> Self {
        Self { clients }
    }

    pub fn is_allowed(&self, client_id: &ClientId) -> bool {
        self.clients.contains(client_id)
    }

    pub fn clients(&self) -> &HashSet<ClientId> {
        &self.clients
    }

    pub fn add(&mut self, client: ClientId) {
        self.clients.insert(client);
    }

    pub fn remove(&mut self, client: &ClientId) {
        self.clients.remove(client);
    }
}

impl RedisModel for AllowedClients {
    type Key = &'static str;
    type Value = String;

    fn key(&self) -> redis::Result<Self::Key> {
        Ok("allowed_clients")
    }

    fn key_ref(&self) -> &Self::Key {
        &"allowed_clients"
    }

    fn value_ref(&self) -> &Self::Value {
        unimplemented!()
    }
}
// endregion: --- Allowed Clients
