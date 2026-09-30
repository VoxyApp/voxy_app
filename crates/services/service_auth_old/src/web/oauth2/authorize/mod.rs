// web/oauth2/authorize/mod.rs - ПОСЛЕ РЕФАКТОРИНГА

mod confirm;

pub use confirm::{get_confirm_form, post_confirm_handler};

use axum::{
    Extension,
    extract::{Query, State},
    response::{IntoResponse, Redirect},
};
use lib_web::{
    Error, Result,
    auth::{
        Prompt,
        errors::{AuthorizeError, MissingError},
        token::Attributes,
    },
    middleware::mw_auth::CtxW,
    oauth2::tenants::TenantCache,
    protocol::{Flags, Region, TrustLevel, identifiers::TenantId},
    validate::Validated,
};
use tower_cookies::Cookies;
use tracing::debug;

use crate::{
    models::auth::{
        authorize::{
            AuthorizeContinueParams, AuthorizeFirstParams, PackedAuthorizeState, StateSecret,
        },
        token::{PackedTokenState, TokenSecret},
    },
    services::{ClientService, RedisService, UserService},
    web::oauth2::utils,
};

// ==================== FIRST AUTHORIZE ====================
pub async fn first_authorize(
    cookies: Cookies,
    Extension(tenant_id): Extension<TenantId>,
    ctx: Result<CtxW>,
    State(tenants): State<TenantCache>,
    State(user_service): State<UserService>,
    State(client_service): State<ClientService>,
    State(redis_service): State<RedisService>,
    Validated(Query(req)): Validated<Query<AuthorizeFirstParams>>,
) -> Result<impl IntoResponse> {
    debug!("{:?}", req);

    debug!("First authorize request {:?}", req.perms);

    // Проверяем наличие tenant в кеше
    if !tenants.contains_id(&tenant_id).await {
        debug!("Tenant not found in cache: {:?}", tenant_id);
        return Err(Error::OAuth2(AuthorizeError::TenantNotFound.into()));
    }

    let redirect_uri_bytes = req.redirect_uri.as_bytes();
    let prompt = req.prompt.unwrap_or_default();

    // 1. Проверяем client через ClientService
    let client = client_service
        .validate_for_authorize(req.client_id, tenant_id, redirect_uri_bytes)
        .await?;

    // 2. Генерируем секрет и создаем state
    let secret = StateSecret::generate();
    let attributes = Attributes {
        tenant_id,
        region: Region::Unknown,
        trust_level: TrustLevel::User,
        flags: Flags(0),
        _reserved: 0,
    };

    let mut auth_state = PackedAuthorizeState::new(req, &secret, attributes)?;

    // 3. Определяем, есть ли пользователь (в зависимости от prompt)
    match prompt {
        Prompt::None => {
            // Должна быть существующая сессия
            let CtxW(ctx) = ctx.map_err(|_| Error::OAuth2(MissingError::Cookie.into()))?;
            let user_id = ctx
                .user_id()
                .ok_or_else(|| Error::OAuth2(MissingError::UserId.into()))?;

            let user = user_service
                .validate_by_id(user_id, auth_state.attributes.tenant_id, auth_state.perms)
                .await?;

            let updated_attributes = UserService::attributes_from_user(&user);
            auth_state = auth_state.with_user(user.id, user.perms, updated_attributes);
        }

        Prompt::Login => {
            // Принудительный логин - ничего не добавляем
        }

        Prompt::Submit => {
            // Если есть сессия - используем актуальные данные из БД
            if let Ok(CtxW(ctx)) = ctx {
                if let Some(user_id) = ctx.user_id() {
                    let user = user_service
                        .validate_by_id(user_id, auth_state.attributes.tenant_id, auth_state.perms)
                        .await?;

                    let updated_attributes = UserService::attributes_from_user(&user);
                    auth_state = auth_state.with_user(user.id, user.perms, updated_attributes);
                }
            }
        }
    }

    // 4. Упаковываем state и устанавливаем куки
    let packed = auth_state.pack()?;
    utils::set_auth_secret(&cookies, &secret);

    // 5. Если нет пользователя - на логин
    if auth_state.user_id().is_none() {
        return Ok(Redirect::to(&format!("/login?packed={}", packed)));
    }

    // 6. Если нужен confirm - перенаправляем
    if !auth_state.is_confirmed() && client.require_consent {
        return Ok(Redirect::to(&format!(
            "/authorize/confirm?packed={}",
            packed
        )));
    }

    // 7. Иначе сразу генерируем код
    let code = generate_code(auth_state, &cookies, &redis_service).await?;
    Ok(Redirect::to(&code))
}

// ==================== CONTINUE AUTHORIZE ====================
pub async fn continue_authorize(
    cookies: Cookies,
    State(client_service): State<ClientService>,
    State(redis_service): State<RedisService>,
    Validated(Query(req)): Validated<Query<AuthorizeContinueParams>>,
) -> Result<impl IntoResponse> {
    debug!("Continue authorize request");

    // 1. Распаковываем существующий state
    let auth_state = PackedAuthorizeState::unpack(&req.packed)
        .map_err(|_| Error::OAuth2(AuthorizeError::InvalidState.into()))?;

    // 2. Проверяем state
    let secret = utils::get_auth_secret(&cookies)?;
    auth_state.check(&secret)?;

    // 3. Проверяем наличие пользователя
    if auth_state.user_id().is_none() {
        return Err(Error::OAuth2(MissingError::UserId.into()));
    }

    // 4. Проверяем client (еще раз для безопасности)
    let client = client_service
        .validate_for_authorize(
            auth_state.client_id(),
            auth_state.tenant_id(),
            auth_state.redirect_uri_bytes(),
        )
        .await?;

    // 5. Если нужен confirm
    if !auth_state.is_confirmed() && client.require_consent {
        return Ok(Redirect::to(&format!(
            "/authorize/confirm?packed={}",
            req.packed
        )));
    }

    // 6. Генерируем код
    let code = generate_code(auth_state, &cookies, &redis_service).await?;
    Ok(Redirect::to(&code))
}

// ==================== ГЕНЕРАЦИЯ КОДА ====================
async fn generate_code(
    auth_state: PackedAuthorizeState,
    cookies: &Cookies,
    redis_service: &RedisService,
) -> Result<String> {
    // 1. Генерируем секрет для token state
    let token_secret = TokenSecret::generate();

    // 2. Получаем user_id (должен быть Some)
    let user_id = auth_state
        .user_id()
        .ok_or_else(|| Error::OAuth2(MissingError::UserId.into()))?;

    // 3. Создаем PackedTokenState
    let token_state = PackedTokenState::new(
        auth_state.client_id(),
        user_id,
        auth_state.redirect_uri.clone(),
        auth_state.granted_perms,
        Some(auth_state.code_challenge),
        &token_secret,
        auth_state.attributes,
    );

    // 4. Упаковываем в строку
    let code = token_state.pack()?;

    // 5. Сохраняем token_secret в Redis
    redis_service
        .store_token_secret(token_state.nonce.as_bytes(), &token_secret.as_bytes(), 60)
        .await?;

    // 6. Удаляем auth_secret (уже не нужен)
    utils::remove_auth_secret(cookies);

    // 7. Возвращаем URL с code и original_state
    let original_state = auth_state.original_state();

    Ok(format!(
        "{}?code={}&state={}",
        auth_state.redirect_uri_str()?,
        code,
        original_state.to_base64()
    ))
}
