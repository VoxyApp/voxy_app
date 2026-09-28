//! OAuth2 flow orchestrator.
//!
//! Фасад над `UserService`, `ClientService`, `SessionService`, `TokenService`.
//! Инкапсулирует три grant type:
//!
//! - `authorization_code` — обмен кода на токены (PKCE обязателен).
//! - `refresh_token` — ротация refresh-токена (compromise detection в `SessionService`).
//! - `client_credentials` — server-to-server, без user.
//!
//! Хендлеры тонкие: парсят `TokenRequest`, вызывают `OAuth2Service::handle_*`,
//! мапят `Error` → `OAuth2Error` на выходе.

use std::sync::Arc;

use grapple_db::redis::Client as RedisClient;
use lib_auth::{
    ClientSecret, CodeVerifier, RedirectUri, TokenType,
    errors::{MatchingError, TokenError},
    token::TokenResponse,
};
use lib_crypto::sym::StateCrypto;
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, IdUuid, SessionId, TenantId},
};
use lib_token::Attributes;
use tower_cookies::Cookies;

use crate::{
    config::service_config,
    oauth2::{PackedAuthorizeState, TokenSecret, store_token_secret},
};
use crate::{
    ctx::Ctx,
    oauth2::{AuthorizeFirstParams, PackedTokenState, SessionSecret, take_token_secret},
};
use crate::{
    error::{Error, Result},
    web::cookie,
};
use crate::{
    oauth2::StateSecret,
    services::{ClientService, SessionService, TokenService, UserService, ValidatedUser},
};

// =============================================================
// Service
// =============================================================

pub struct OAuth2Service {
    users: Arc<UserService>,
    clients: Arc<ClientService>,
    sessions: Arc<SessionService>,
    tokens: Arc<TokenService>,
    redis: Arc<RedisClient>,
    crypto: Arc<StateCrypto>,
}

impl OAuth2Service {
    pub fn new(
        users: Arc<UserService>,
        clients: Arc<ClientService>,
        sessions: Arc<SessionService>,
        tokens: Arc<TokenService>,
        redis: Arc<RedisClient>,
        crypto: Arc<StateCrypto>,
    ) -> Self {
        Self {
            users,
            clients,
            sessions,
            tokens,
            redis,
            crypto,
        }
    }

    // =========================================================
    // authorization_code
    // =========================================================

    /// Обменять `code` на пару access/refresh.
    ///
    /// 1. Распаковать `code` через `StateCrypto` → `PackedTokenState`.
    /// 2. Tenant match.
    /// 3. Client match.
    /// 4. Достать `TokenSecret` из Redis по `nonce` (GETDEL — одноразово).
    /// 5. Проверить hash + срок.
    /// 6. Проверить PKCE (обязателен).
    /// 7. Валидировать client (public/confidential) — confidential обязан
    ///    предъявить `client_secret`.
    /// 8. Перечитать user для актуальных perms/attributes.
    /// 9. Пересечение `granted_perms` с актуальными.
    /// 10. Создать сессию.
    /// 11. Выдать access + refresh.
    pub async fn handle_authorization_code(
        &self,
        code: &str,
        client_id: ClientId,
        client_secret: Option<&[u8]>,
        code_verifier: CodeVerifier,
        tenant_id: TenantId,
        ip: Option<String>,
        user_agent: Option<String>,
    ) -> Result<TokenResponse> {
        // 1. Unpack code
        let token_state = PackedTokenState::unpack(code, &self.crypto)
            .map_err(|_| Error::Auth(TokenError::InvalidCode.into()))?;

        // 2. Tenant match
        if token_state.attributes.tenant_id != tenant_id {
            return Err(Error::Auth(MatchingError::TenantIdNotMatching.into()));
        }

        // 3. Client match
        if token_state.client_id != client_id {
            return Err(Error::Auth(MatchingError::ClientIdNotMatching.into()));
        }

        // 4. Extract one-time TokenSecret from Redis
        let token_secret = take_token_secret(&self.redis, &token_state.nonce)
            .await?
            .ok_or_else(|| Error::Auth(TokenError::CodeExpired.into()))?;

        // 5. Verify state (exp + hash)
        token_state.check(&token_secret)?;

        // 6. PKCE — обязателен
        if !token_state.verify_code_verifier(&code_verifier) {
            return Err(Error::Auth(TokenError::InvalidVerifier.into()));
        }

        // 7. Validate client for token endpoint
        //    - public  → client_secret должен быть None
        //    - private → client_secret обязателен и должен совпасть
        let client = self
            .clients
            .validate_for_token(token_state.client_id, tenant_id, client_secret)
            .await?;

        // 8. Re-validate user (perms could have changed since /authorize)
        let user = self
            .users
            .validate_by_id(token_state.user_id, token_state.attributes.tenant_id, None)
            .await?;

        // 9. Defense in depth: пересекаем всё
        let granted = token_state.granted_perms & client.perms() & user.perms;

        // 10. Create session
        let validated = ValidatedUser {
            id: user.id,
            username: user.username,
            perms: granted,
            attributes: user.attributes,
        };
        let client_id_typed = client.id();
        let (session, refresh_secret) = self
            .sessions
            .create(
                &validated,
                client_id_typed,
                ip.as_deref(),
                user_agent.as_deref(),
            )
            .await?;

        let session_id = session.id;

        // 11. Issue tokens
        let access = self.tokens.generate_access(
            Some(user.id),
            client_id_typed,
            session_id,
            granted,
            user.attributes,
        )?;

        let refresh = self.tokens.generate_refresh(
            Some(user.id),
            client_id_typed,
            session_id,
            user.attributes.tenant_id,
            &refresh_secret,
        )?;

        Ok(TokenResponse {
            token_type: TokenType::Bearer,
            access_token: access,
            refresh_token: refresh,
            session_id,
            id_token: None,
            nonce: None,
            perms: granted,
            expires_in: service_config().ACCESS_TOKEN_DURATION_SEC,
        })
    }

    // =========================================================
    // refresh_token
    // =========================================================

    /// Обменять `refresh_token` на новую пару access/refresh.
    ///
    /// Confidential client обязан предъявить `client_secret`.
    /// Ротация refresh-секрета и компромисс-детект — в `SessionService::refresh`.
    pub async fn handle_refresh_token(
        &self,
        refresh_token: &str,
        client_id: ClientId,
        client_secret: Option<&[u8]>,
        tenant_id: TenantId,
        _ip: Option<String>,
        _user_agent: Option<String>,
    ) -> Result<TokenResponse> {
        // 1. Verify refresh token signature + type
        let refresh_payload = self.tokens.verify_refresh(refresh_token)?;

        // 2. Client / tenant match
        if refresh_payload.client_id != client_id {
            return Err(Error::Auth(MatchingError::ClientIdNotMatching.into()));
        }
        if refresh_payload.tenant_id != tenant_id {
            return Err(Error::Auth(MatchingError::TenantIdNotMatching.into()));
        }

        // 3. Validate client (must be active; confidential — с секретом)
        let client = self
            .clients
            .validate_for_token(refresh_payload.client_id, tenant_id, client_secret)
            .await?;

        // 4. Load session projection (для verify + rotate)
        let check = self
            .sessions
            .find_for_refresh(refresh_payload.tenant_id, refresh_payload.session_id)
            .await?;

        // 5. Пересчитать актуальные perms ДО refresh.
        //    Текущие client.perms (уже получили) & текущие user.perms.
        let user_perms = if let Some(user_id) = refresh_payload.user_id {
            self.users
                .validate_by_id(user_id, refresh_payload.tenant_id, None)
                .await?
                .perms
        } else {
            // client_credentials: user отсутствует, поэтому user_perms
            // нейтрален для `&` — итог ограничен только client_perms.
            PermMask::all()
        };

        let new_perms = client.perms() & user_perms;

        // 6. Rotate — verify secret + extend + rotate + сохранить новые perms.
        let old_secret = SessionSecret::from_bytes(refresh_payload.secret);
        let new_secret = self
            .sessions
            .refresh(&check, &old_secret, new_perms, refresh_payload.client_id)
            .await?;

        // 7. Load fresh session (attrs + уже обновлённый perms в БД)
        let session = self
            .sessions
            .find_by_id(refresh_payload.tenant_id, refresh_payload.session_id)
            .await?;

        let attrs = Attributes {
            tenant_id: session.tenant_id(),
            region: session.region(),
            trust_level: session.trust_level(),
            flags: session.flags(),
            _reserved: 0,
        };

        // 8. Issue new pair — perms те же, что сохранили в БД
        let access = self.tokens.generate_access(
            refresh_payload.user_id,
            refresh_payload.client_id,
            refresh_payload.session_id,
            new_perms,
            attrs,
        )?;

        let refresh = self.tokens.generate_refresh(
            refresh_payload.user_id,
            refresh_payload.client_id,
            refresh_payload.session_id,
            refresh_payload.tenant_id,
            &new_secret,
        )?;

        Ok(TokenResponse {
            token_type: TokenType::Bearer,
            access_token: access,
            refresh_token: refresh,
            session_id: refresh_payload.session_id,
            id_token: None,
            nonce: None,
            perms: new_perms,
            expires_in: service_config().ACCESS_TOKEN_DURATION_SEC,
        })
    }

    // =========================================================
    // client_credentials
    // =========================================================

    pub async fn handle_client_credentials(
        &self,
        client_id: ClientId,
        client_secret: &ClientSecret,
        tenant_id: TenantId,
        ip: Option<String>,
        user_agent: Option<String>,
    ) -> Result<TokenResponse> {
        // 1. Validate client (confidential + secret check)
        let client = self
            .clients
            .validate_for_token(client_id, tenant_id, Some(client_secret.as_ref()))
            .await?;

        // 2. Attributes for client session
        let attrs = Attributes {
            tenant_id,
            region: Region::Unknown,
            trust_level: TrustLevel::User,
            flags: Flags(0),
            _reserved: 0,
        };
        let perms = client.perms();

        // 3. Session without user
        let (session, refresh_secret) = self
            .sessions
            .create_for_client(
                client_id,
                attrs,
                perms,
                ip.as_deref(),
                user_agent.as_deref(),
            )
            .await?;

        let session_id = session.id;

        // 4. Tokens
        let access = self
            .tokens
            .generate_access(None, client_id, session_id, perms, attrs)?;

        let refresh = self.tokens.generate_refresh(
            None,
            client_id,
            session_id,
            tenant_id,
            &refresh_secret,
        )?;

        Ok(TokenResponse {
            token_type: TokenType::Bearer,
            access_token: access,
            refresh_token: refresh,
            session_id,
            id_token: None,
            nonce: None,
            perms,
            expires_in: service_config().ACCESS_TOKEN_DURATION_SEC,
        })
    }

    pub fn crypto(&self) -> &StateCrypto {
        &self.crypto
    }
}

// =============================================================
// handle_authorize_first
// =============================================================

/// Результат первого вызова `/authorize`.
#[derive(Debug)]
pub enum AuthorizeOutcome {
    RedirectToLogin { packed: String },
    RedirectToContinue { packed: String },
}

impl OAuth2Service {
    /// `/authorize` — первый вызов.
    ///
    /// 1. Проверяет клиента (tenant + redirect_uri).
    /// 2. Проверяет, что requested ⊆ client.perms.
    /// 3. Создаёт `PackedAuthorizeState` + `auth_secret` cookie.
    /// 4. Решает: нужен ли `/login`, или можно сразу в `/authorize/continue`.
    pub async fn handle_authorize_first(
        &self,
        params: AuthorizeFirstParams,
        tenant_id: TenantId,
        ctx: Option<Ctx>,
        cookies: &Cookies,
    ) -> Result<AuthorizeOutcome> {
        // 1. Валидируем клиента (tenant + redirect_uri)
        let redirect_uri_str = params.redirect_uri.as_str()?;
        let client = self
            .clients
            .validate_for_authorize(params.client_id, tenant_id, redirect_uri_str)
            .await?;

        // 2. Клиент не может запросить больше, чем ему разрешено.
        if let Some(requested) = params.perms {
            if !client.perms().has_all_mask(requested) {
                return Err(Error::Auth(
                    lib_auth::errors::AuthorizeError::InsufficientClientPermissions.into(),
                ));
            }
        }

        // 3. Генерируем StateSecret + PackedAuthorizeState
        let secret = StateSecret::try_rand()?;

        let mut auth_state = PackedAuthorizeState::new(params, &secret)?;

        // 4. Решаем по prompt
        let prompt = auth_state.prompt;

        match prompt {
            // prompt=none: запрещено показывать UI.
            // Если сессии нет — ошибка `login_required`.
            lib_auth::Prompt::None => {
                let Some(ctx) = ctx else {
                    return Err(Error::Auth(
                        lib_auth::errors::AuthorizeError::LoginRequired.into(),
                    ));
                };
                let Some(user_id) = ctx.user_id() else {
                    return Err(Error::Auth(
                        lib_auth::errors::AuthorizeError::LoginRequired.into(),
                    ));
                };

                let user = self
                    .users
                    .validate_by_id(user_id, tenant_id, auth_state.perms)
                    .await?;

                auth_state = auth_state.with_user(user.id, user.perms, user.attributes, &secret)?;
            }

            // prompt=login: принудительный логин
            lib_auth::Prompt::Login => {
                cookie::set_auth_secret(cookies, &secret);
                let packed = auth_state.pack(&self.crypto)?;
                return Ok(AuthorizeOutcome::RedirectToLogin { packed });
            }

            // prompt=submit или не задан: если есть сессия — используем
            lib_auth::Prompt::Submit => {
                if let Some(ctx) = ctx {
                    if let Some(user_id) = ctx.user_id() {
                        let user = self
                            .users
                            .validate_by_id(user_id, tenant_id, auth_state.perms)
                            .await?;

                        auth_state =
                            auth_state.with_user(user.id, user.perms, user.attributes, &secret)?;
                    }
                }
            }
        }

        // 5. Устанавливаем cookie + packed
        cookie::set_auth_secret(cookies, &secret);
        let packed = auth_state.pack(&self.crypto)?;

        // 6. Если user_id нет — на /login
        if auth_state.user_id().is_none() {
            return Ok(AuthorizeOutcome::RedirectToLogin { packed });
        }

        // 7. Иначе — на /authorize/continue (consent решает он)
        Ok(AuthorizeOutcome::RedirectToContinue { packed })
    }
}

// =============================================================
// handle_continue
// =============================================================
#[derive(Debug)]
pub enum ContinueOutcome {
    RedirectToLogin {
        packed: String,
    },
    RedirectToConfirm {
        packed: String,
    },
    RedirectToClient {
        redirect_uri: lib_auth::RedirectUri,
        code: String,
        state: String,
    },
}

impl OAuth2Service {
    /// `/authorize/continue` — финализатор flow.
    ///
    /// Сюда возвращаются все промежуточные шаги (login, confirm, totp).
    /// Проверяет состояние и решает: нужен ли ещё шаг, или пора выдавать код.
    pub async fn handle_continue(
        &self,
        packed: &str,
        cookies: &Cookies,
    ) -> Result<ContinueOutcome> {
        // 1. Unpack + verify secret
        let auth_state = PackedAuthorizeState::unpack(packed, &self.crypto)?;
        let secret = cookie::get_auth_secret(cookies)?;
        auth_state.check(&secret)?;

        // 2. user_id обязателен
        let Some(user_id) = auth_state.user_id() else {
            // Нет user_id — вернуть на login
            return Ok(ContinueOutcome::RedirectToLogin {
                packed: packed.to_string(),
            });
        };

        auth_state.check_with_user(&secret, user_id)?;

        // 3. Проверяем клиента (повторно, для безопасности)
        let client = self
            .clients
            .validate_for_authorize(
                auth_state.client_id(),
                auth_state.tenant_id(),
                auth_state.redirect_uri_str()?,
            )
            .await?;

        // 4. require_consent
        if client.require_consent && !auth_state.is_confirmed() {
            // prompt=none: consent запрещён без UI → ошибка `consent_required`
            if auth_state.prompt == lib_auth::Prompt::None {
                return Err(Error::Auth(
                    lib_auth::errors::AuthorizeError::ConsentRequired.into(),
                ));
            }
            return Ok(ContinueOutcome::RedirectToConfirm {
                packed: packed.to_string(),
            });
        }

        // 5. Всё ок — выдаём код
        let issued = self.issue_code(auth_state).await?;

        Ok(ContinueOutcome::RedirectToClient {
            redirect_uri: issued.redirect_uri,
            code: issued.code,
            state: issued.state,
        })
    }
}

// =============================================================
// issue_code
// =============================================================

pub struct IssuedCode {
    pub redirect_uri: lib_auth::RedirectUri,
    pub code: String,
    pub state: String,
}

impl OAuth2Service {
    /// Создаёт authorization code.
    ///
    /// 1. Генерирует `TokenSecret` (одноразовый, хранится в Redis).
    /// 2. Создаёт `PackedTokenState` с `code_challenge` для PKCE.
    /// 3. Упаковывает в `code`.
    ///
    /// `redirect_uri` возвращается как `RedirectUri` (Bytes),
    /// чтобы избежать лишней аллокации при склейке URL.
    pub async fn issue_code(&self, auth_state: PackedAuthorizeState) -> Result<IssuedCode> {
        let user_id = auth_state
            .user_id()
            .ok_or_else(|| Error::Auth(lib_auth::errors::MissingError::UserId.into()))?;

        // 1. Одноразовый TokenSecret
        let token_secret = TokenSecret::try_rand()?;

        // 2. PackedTokenState
        let token_state = PackedTokenState::new(
            auth_state.client_id,
            user_id,
            auth_state.redirect_uri.clone(), // Bytes::clone — refcount
            auth_state.granted_perms,
            auth_state.code_challenge.clone(),
            auth_state.attributes,
            &token_secret,
        )?;

        // 3. Pack + store
        let code = token_state.pack(&self.crypto)?;
        store_token_secret(&self.redis, &token_state.nonce, &token_secret).await?;

        Ok(IssuedCode {
            redirect_uri: auth_state.redirect_uri,
            code,
            state: auth_state.original_state.to_base64(),
        })
    }
}

#[cfg(test)]
mod tests {
    use lib_auth::{
        ClientSecret, CodeChallengeMethod, CodeVerifier, RedirectUri,
        errors::{MatchingError, SessionError, TokenError},
        token::TokenResponse,
    };
    use lib_crypto::random::TryRandom;
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
    };
    use lib_sqlx::AsDb;
    use lib_token::Attributes;

    use super::{ContinueOutcome, OAuth2Service};
    use crate::oauth2::{PackedTokenState, TokenSecret, store_token_secret};
    use crate::test_utils::*;

    // =============================================================
    // helpers
    // =============================================================

    fn attrs_for(tenant: TenantId) -> Attributes {
        Attributes {
            tenant_id: tenant,
            region: Region::Europe,
            trust_level: TrustLevel::User,
            flags: Flags(0),
            _reserved: 0,
        }
    }

    async fn prepare_code(
        svc: &OAuth2Service,
        redis: &grapple_db::redis::Client,
        client: ClientId,
        user_id: UserId,
        tenant: TenantId,
        granted_perms: PermMask,
    ) -> (String, CodeVerifier) {
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client,
            user_id,
            RedirectUri::from_str("https://example.com/cb"),
            granted_perms,
            challenge,
            attrs_for(tenant),
            &token_secret,
        )
        .unwrap();

        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        (code, verifier)
    }

    /// Хелпер: `ClientSecret` из `&[u8]` (32 байта) через hex.
    /// Так мы получаем **тот же** secret, что захешировали в `hash_client_secret`.
    fn client_secret_from_bytes(bytes: &[u8]) -> ClientSecret {
        let hex_str = lib_crypto::hex::encode(bytes);
        ClientSecret::from_hex(&hex_str).expect("valid hex")
    }

    // =============================================================
    // authorization_code
    // =============================================================

    #[sqlx::test]
    async fn auth_code_success(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let (code, verifier) = prepare_code(
            &svc,
            &redis,
            client,
            user_id,
            tenant,
            PermMask::from_bits(0b1011),
        )
        .await;

        let resp = svc
            .handle_authorization_code(&code, client, None, verifier, tenant, None, None)
            .await
            .unwrap();

        assert_eq!(resp.perms, PermMask::from_bits(0b1011));
        assert!(!resp.access_token.is_empty());
        assert!(!resp.refresh_token.is_empty());
    }

    #[sqlx::test]
    async fn auth_code_invalid_unpack(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = make_oauth2_service(pool, redis).await;
        let verifier = CodeVerifier::try_rand().unwrap();

        let err = svc
            .handle_authorization_code(
                "garbage-not-base64",
                client,
                None,
                verifier,
                tenant,
                None,
                None,
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::InvalidCode))
        ));
    }

    #[sqlx::test]
    async fn auth_code_tenant_mismatch(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let ta = make_tenant(&pool, "a").await;
        let tb = make_tenant(&pool, "b").await;
        let client = make_client(&pool, ta).await;
        let user_id = make_user(&pool, ta).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let (code, verifier) =
            prepare_code(&svc, &redis, client, user_id, ta, PermMask::all()).await;

        let err = svc
            .handle_authorization_code(&code, client, None, verifier, tb, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Matching(
                MatchingError::TenantIdNotMatching
            ))
        ));
    }

    #[sqlx::test]
    async fn auth_code_client_mismatch(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client_a = make_client(&pool, tenant).await;
        let client_b = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let (code, verifier) =
            prepare_code(&svc, &redis, client_a, user_id, tenant, PermMask::all()).await;

        let err = svc
            .handle_authorization_code(&code, client_b, None, verifier, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Matching(
                MatchingError::ClientIdNotMatching
            ))
        ));
    }

    #[sqlx::test]
    async fn auth_code_already_used(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let (code, verifier) =
            prepare_code(&svc, &redis, client, user_id, tenant, PermMask::all()).await;

        let _ = svc
            .handle_authorization_code(&code, client, None, verifier.clone(), tenant, None, None)
            .await
            .unwrap();

        let err = svc
            .handle_authorization_code(&code, client, None, verifier, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::CodeExpired))
        ));
    }

    #[sqlx::test]
    async fn auth_code_bad_pkce(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let (code, _) = prepare_code(&svc, &redis, client, user_id, tenant, PermMask::all()).await;

        let wrong = CodeVerifier::try_rand().unwrap();
        let err = svc
            .handle_authorization_code(&code, client, None, wrong, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::InvalidVerifier))
        ));
    }

    #[sqlx::test]
    async fn auth_code_perms_intersected_with_user(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let (code, verifier) = prepare_code(
            &svc,
            &redis,
            client,
            user_id,
            tenant,
            PermMask::from_bits(0b1111),
        )
        .await;

        let resp = svc
            .handle_authorization_code(&code, client, None, verifier, tenant, None, None)
            .await
            .unwrap();

        assert_eq!(resp.perms.to_bits(), 0b0001);
    }

    #[sqlx::test]
    async fn auth_code_perms_intersected_with_client(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client_with_perms(&pool, tenant, PermMask::from_bits(0b0011)).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b1111)).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let (code, verifier) = prepare_code(
            &svc,
            &redis,
            client,
            user_id,
            tenant,
            PermMask::from_bits(0b1111),
        )
        .await;

        let resp = svc
            .handle_authorization_code(&code, client, None, verifier, tenant, None, None)
            .await
            .unwrap();

        assert_eq!(resp.perms.to_bits(), 0b0011);
    }

    #[sqlx::test]
    async fn auth_code_user_deactivated(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool.clone(), redis.clone()).await;
        let (code, verifier) =
            prepare_code(&svc, &redis, client, user_id, tenant, PermMask::all()).await;

        sqlx::query("UPDATE users SET is_active = false WHERE tenant_id = $1 AND id = $2")
            .bind(tenant.as_db())
            .bind(user_id.as_db())
            .execute(&pool)
            .await
            .unwrap();

        let err = svc
            .handle_authorization_code(&code, client, None, verifier, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Login(
                lib_auth::errors::LoginError::UserDeactivated
            ))
        ));
    }

    // =============================================================
    // refresh_token
    // =============================================================

    async fn issue_first_tokens(
        svc: &OAuth2Service,
        redis: &grapple_db::redis::Client,
        client: ClientId,
        user_id: UserId,
        tenant: TenantId,
        perms: PermMask,
    ) -> TokenResponse {
        let (code, verifier) = prepare_code(svc, redis, client, user_id, tenant, perms).await;
        svc.handle_authorization_code(&code, client, None, verifier, tenant, None, None)
            .await
            .unwrap()
    }

    #[sqlx::test]
    async fn refresh_token_rotates(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let first = issue_first_tokens(
            &svc,
            &redis,
            client,
            user_id,
            tenant,
            PermMask::from_bits(0b1011),
        )
        .await;

        let second = svc
            .handle_refresh_token(&first.refresh_token, client, None, tenant, None, None)
            .await
            .unwrap();

        assert_ne!(first.refresh_token, second.refresh_token);
        assert_eq!(first.session_id, second.session_id);
        assert_eq!(first.perms, second.perms);
    }

    #[sqlx::test]
    async fn refresh_token_replay_compromised(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let first = issue_first_tokens(
            &svc,
            &redis,
            client,
            user_id,
            tenant,
            PermMask::from_bits(0b1011),
        )
        .await;

        let _ = svc
            .handle_refresh_token(&first.refresh_token, client, None, tenant, None, None)
            .await
            .unwrap();

        let err = svc
            .handle_refresh_token(&first.refresh_token, client, None, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(SessionError::Compromised))
        ));
    }

    #[sqlx::test]
    async fn refresh_token_picks_up_user_perms_change(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        let role_id = link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

        let svc = make_oauth2_service(pool.clone(), redis.clone()).await;
        let first = issue_first_tokens(
            &svc,
            &redis,
            client,
            user_id,
            tenant,
            PermMask::from_bits(0b1011),
        )
        .await;
        assert_eq!(first.perms.to_bits(), 0b1011);

        detach_role(&pool, tenant, user_id, role_id).await;

        let second = svc
            .handle_refresh_token(&first.refresh_token, client, None, tenant, None, None)
            .await
            .unwrap();

        assert_eq!(second.perms.to_bits(), 0);

        let session = svc
            .sessions
            .find_by_id(tenant, first.session_id)
            .await
            .unwrap();
        assert_eq!(PermMask::from_bytes(session.perms).to_bits(), 0);
    }

    #[sqlx::test]
    async fn refresh_token_tenant_mismatch(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let ta = make_tenant(&pool, "a").await;
        let tb = make_tenant(&pool, "b").await;
        let client = make_client(&pool, ta).await;
        let user_id = make_user(&pool, ta).await;
        link_role(&pool, ta, user_id, PermMask::from_bits(0b1011)).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let first = issue_first_tokens(&svc, &redis, client, user_id, ta, PermMask::all()).await;

        let err = svc
            .handle_refresh_token(&first.refresh_token, client, None, tb, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Matching(
                MatchingError::TenantIdNotMatching
            ))
        ));
    }

    #[sqlx::test]
    async fn refresh_token_client_mismatch(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client_a = make_client(&pool, tenant).await;
        let client_b = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b1011)).await;

        let svc = make_oauth2_service(pool, redis.clone()).await;
        let first =
            issue_first_tokens(&svc, &redis, client_a, user_id, tenant, PermMask::all()).await;

        let err = svc
            .handle_refresh_token(&first.refresh_token, client_b, None, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Matching(
                MatchingError::ClientIdNotMatching
            ))
        ));
    }

    // =============================================================
    // client_credentials
    // =============================================================

    #[sqlx::test]
    async fn client_credentials_success(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;

        let secret: &[u8; 32] = b"0123456789abcdef0123456789abcdef";
        let (hash, salt) = hash_client_secret(secret).await;
        let client = make_private_client(&pool, tenant, &hash, salt).await;

        let svc = make_oauth2_service(pool, redis).await;
        let secret_typed = client_secret_from_bytes(secret);

        let resp = svc
            .handle_client_credentials(client, &secret_typed, tenant, None, None)
            .await
            .unwrap();

        assert!(!resp.access_token.is_empty());
        assert!(!resp.refresh_token.is_empty());
        assert_eq!(resp.perms.to_bits(), PermMask::all().to_bits());
    }

    #[sqlx::test]
    async fn client_credentials_wrong_secret(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;

        let secret: &[u8; 32] = b"0123456789abcdef0123456789abcdef";
        let (hash, salt) = hash_client_secret(secret).await;
        let client = make_private_client(&pool, tenant, &hash, salt).await;

        let svc = make_oauth2_service(pool, redis).await;
        let wrong = ClientSecret::try_rand().unwrap();

        let err = svc
            .handle_client_credentials(client, &wrong, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientSecretNotSet))
        ));
    }

    #[sqlx::test]
    async fn client_credentials_public_client_rejected(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = make_oauth2_service(pool, redis).await;
        let secret = ClientSecret::try_rand().unwrap();

        let err = svc
            .handle_client_credentials(client, &secret, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientNotPrivate))
        ));
    }

    #[sqlx::test]
    async fn client_credentials_confidential_no_secret_hash(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client_full(
            &pool,
            tenant,
            PermMask::all(),
            true,
            false,
            &["https://example.com/cb".to_string()],
            None,
            None,
        )
        .await;

        let svc = make_oauth2_service(pool, redis).await;
        let secret = ClientSecret::try_rand().unwrap();

        let err = svc
            .handle_client_credentials(client, &secret, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientSecretNotSet))
        ));
    }

    #[sqlx::test]
    async fn client_credentials_inactive_client(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;

        let secret: &[u8; 32] = b"0123456789abcdef0123456789abcdef";
        let (hash, salt) = hash_client_secret(secret).await;
        let client = make_private_client(&pool, tenant, &hash, salt).await;

        sqlx::query("UPDATE clients SET is_active = false WHERE tenant_id = $1 AND id = $2")
            .bind(tenant.as_db())
            .bind(client.as_db())
            .execute(&pool)
            .await
            .unwrap();

        let svc = make_oauth2_service(pool, redis).await;
        let secret_typed = client_secret_from_bytes(secret);

        let err = svc
            .handle_client_credentials(client, &secret_typed, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(TokenError::ClientDeactivated))
        ));
    }

    // =============================================================
    // client.perms superset
    // =============================================================

    #[sqlx::test]
    async fn client_perms_superset_check(pool: sqlx::PgPool) {
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client_with_perms(&pool, tenant, PermMask::from_bits(0b0001)).await;

        let svc = make_client_service(pool);
        let found = svc
            .validate_for_authorize(client, tenant, "https://example.com/cb")
            .await
            .unwrap();

        let client_perms = found.perms();
        assert!(client_perms.has_all_mask(PermMask::from_bits(0b0001)));
        assert!(!client_perms.has_all_mask(PermMask::from_bits(0b0011)));
    }

    // =============================================================
    // handle_authorize_first
    // =============================================================

    use crate::services::AuthorizeOutcome;
    use lib_auth::Prompt;
    use lib_auth::errors::AuthorizeError;

    #[sqlx::test]
    async fn authorize_first_no_session_default_prompt_redirects_to_login(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let outcome = svc
            .handle_authorize_first(authorize_params(client, None, None), tenant, None, &cookies)
            .await
            .unwrap();

        assert!(matches!(outcome, AuthorizeOutcome::RedirectToLogin { .. }));
    }

    #[sqlx::test]
    async fn authorize_first_prompt_none_without_session_login_required(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let err = svc
            .handle_authorize_first(
                authorize_params(client, Some(Prompt::None), None),
                tenant,
                None,
                &cookies,
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Authorize(AuthorizeError::LoginRequired))
        ));
    }

    #[sqlx::test]
    async fn authorize_first_prompt_login_redirects_to_login(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();
        let ctx = ctx_for(user_id, client, tenant);

        let outcome = svc
            .handle_authorize_first(
                authorize_params(client, Some(Prompt::Login), None),
                tenant,
                Some(ctx),
                &cookies,
            )
            .await
            .unwrap();

        assert!(matches!(outcome, AuthorizeOutcome::RedirectToLogin { .. }));
    }

    #[sqlx::test]
    async fn authorize_first_prompt_submit_with_session_redirects_to_continue(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();
        let ctx = ctx_for(user_id, client, tenant);

        let outcome = svc
            .handle_authorize_first(
                authorize_params(client, Some(Prompt::Submit), None),
                tenant,
                Some(ctx),
                &cookies,
            )
            .await
            .unwrap();

        assert!(matches!(
            outcome,
            AuthorizeOutcome::RedirectToContinue { .. }
        ));
    }

    #[sqlx::test]
    async fn authorize_first_requested_perms_exceed_client(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client_with_perms(&pool, tenant, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let err = svc
            .handle_authorize_first(
                authorize_params(client, None, Some(PermMask::from_bits(0b0011))),
                tenant,
                None,
                &cookies,
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Authorize(
                AuthorizeError::InsufficientClientPermissions
            ))
        ));
    }

    #[sqlx::test]
    async fn authorize_first_inactive_client(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        sqlx::query("UPDATE clients SET is_active = false WHERE tenant_id = $1 AND id = $2")
            .bind(tenant.as_db())
            .bind(client.as_db())
            .execute(&pool)
            .await
            .unwrap();

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let err = svc
            .handle_authorize_first(authorize_params(client, None, None), tenant, None, &cookies)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Authorize(
                AuthorizeError::ClientIsDeactivated
            ))
        ));
    }

    #[sqlx::test]
    async fn authorize_first_redirect_uri_not_allowed(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let mut params = authorize_params(client, None, None);
        params.redirect_uri = RedirectUri::from_str("https://evil.com/cb");

        let err = svc
            .handle_authorize_first(params, tenant, None, &cookies)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Authorize(
                AuthorizeError::RedirectUriNotAllowed
            ))
        ));
    }

    // =============================================================
    // handle_continue
    // =============================================================

    #[sqlx::test]
    async fn continue_invalid_packed(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let err = svc
            .handle_continue("not-a-valid-packed", &cookies)
            .await
            .unwrap_err();

        assert!(matches!(err, crate::Error::Crypto(_)));
    }

    #[sqlx::test]
    async fn continue_missing_cookie(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies_with_secret = empty_cookies();

        let (packed, verifier) = make_packed_authorize_state(
            &svc,
            &cookies_with_secret,
            tenant,
            client,
            user_id,
            Prompt::Submit,
            false,
        );

        let cookies_empty = empty_cookies();
        let err = svc
            .handle_continue(&packed, &cookies_empty)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Format(
                lib_auth::errors::FormatError::MissingAuthSecret
            ))
        ));
    }

    #[sqlx::test]
    async fn continue_prompt_none_require_consent_returns_consent_required(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client_full(
            &pool,
            tenant,
            PermMask::all(),
            false,
            true, // require_consent
            &["https://example.com/cb".to_string()],
            None,
            None,
        )
        .await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let (packed, verifier) = make_packed_authorize_state(
            &svc,
            &cookies,
            tenant,
            client,
            user_id,
            Prompt::None,
            false,
        );

        let err = svc.handle_continue(&packed, &cookies).await.unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Authorize(AuthorizeError::ConsentRequired))
        ));
    }

    #[sqlx::test]
    async fn continue_require_consent_redirects_to_confirm(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client_full(
            &pool,
            tenant,
            PermMask::all(),
            false,
            true,
            &["https://example.com/cb".to_string()],
            None,
            None,
        )
        .await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let (packed, verifier) = make_packed_authorize_state(
            &svc,
            &cookies,
            tenant,
            client,
            user_id,
            Prompt::Submit,
            false,
        );

        let outcome = svc.handle_continue(&packed, &cookies).await.unwrap();
        assert!(matches!(outcome, ContinueOutcome::RedirectToConfirm { .. }));
    }

    #[sqlx::test]
    async fn continue_no_consent_required_issues_code(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let (packed, verifier) = make_packed_authorize_state(
            &svc,
            &cookies,
            tenant,
            client,
            user_id,
            Prompt::Submit,
            false,
        );

        let outcome = svc.handle_continue(&packed, &cookies).await.unwrap();
        match outcome {
            ContinueOutcome::RedirectToClient { code, state, .. } => {
                assert!(!code.is_empty());
                assert!(!state.is_empty());
            }
            _ => panic!("expected RedirectToClient"),
        }
    }

    #[sqlx::test]
    async fn continue_confirmed_with_require_consent_issues_code(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client_full(
            &pool,
            tenant,
            PermMask::all(),
            false,
            true,
            &["https://example.com/cb".to_string()],
            None,
            None,
        )
        .await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let (packed, verifier) = make_packed_authorize_state(
            &svc,
            &cookies,
            tenant,
            client,
            user_id,
            Prompt::Submit,
            true, // is_confirmed
        );

        let outcome = svc.handle_continue(&packed, &cookies).await.unwrap();
        assert!(matches!(outcome, ContinueOutcome::RedirectToClient { .. }));
    }

    #[sqlx::test]
    async fn continue_issues_one_shot_code(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool.clone(), redis.clone()).await;
        let cookies = empty_cookies();

        let (packed, verifier) = make_packed_authorize_state(
            &svc,
            &cookies,
            tenant,
            client,
            user_id,
            Prompt::Submit,
            false,
        );

        let outcome = svc.handle_continue(&packed, &cookies).await.unwrap();
        let code = match outcome {
            ContinueOutcome::RedirectToClient { code, .. } => code,
            _ => panic!("expected RedirectToClient"),
        };

        // Первый обмен — успех
        let _ = svc
            .handle_authorization_code(&code, client, None, verifier.clone(), tenant, None, None)
            .await
            .unwrap();

        // Второй обмен — code уже использован
        let err = svc
            .handle_authorization_code(&code, client, None, verifier, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(
                lib_auth::errors::TokenError::CodeExpired
            ))
        ));
    }

    #[sqlx::test]
    async fn authorize_first_prompt_none_with_client_session_returns_login_required(
        pool: sqlx::PgPool,
    ) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        // ctx есть, но user_id = None (client_credentials-сессия)
        let ctx = crate::ctx::Ctx {
            user_id: None,
            client_id: client,
            session_id: SessionId::now_v7(),
            attributes: attrs(tenant),
            perms: PermMask::none(),
        };

        let err = svc
            .handle_authorize_first(
                authorize_params(client, Some(Prompt::None), None),
                tenant,
                Some(ctx),
                &cookies,
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Authorize(AuthorizeError::LoginRequired))
        ));
    }

    #[sqlx::test]
    async fn continue_prompt_none_no_consent_issues_code(pool: sqlx::PgPool) {
        let redis = make_redis().await;
        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant).await; // require_consent = false
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, PermMask::from_bits(0b0001)).await;

        let svc = make_oauth2_service(pool, redis).await;
        let cookies = empty_cookies();

        let (packed, verifier) = make_packed_authorize_state(
            &svc,
            &cookies,
            tenant,
            client,
            user_id,
            Prompt::None,
            false,
        );

        let outcome = svc.handle_continue(&packed, &cookies).await.unwrap();
        assert!(matches!(outcome, ContinueOutcome::RedirectToClient { .. }));
    }
}
