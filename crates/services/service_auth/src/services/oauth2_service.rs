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
    /// 7. Валидировать client (public/confidential).
    /// 8. Перечитать user для актуальных perms/attributes.
    /// 9. Пересечение `granted_perms` с актуальными.
    /// 10. Создать сессию.
    /// 11. Выдать access + refresh.
    pub async fn handle_authorization_code(
        &self,
        code: &str,
        client_id: ClientId,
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
        let client = self
            .clients
            .validate_for_token(token_state.client_id, tenant_id, None)
            .await?;

        // 8. Re-validate user (perms could have changed since /authorize)
        let user = self
            .users
            .validate_by_id(token_state.user_id, token_state.attributes.tenant_id, None)
            .await?;

        // 9. Intersect granted_perms with current user perms
        let granted = token_state.granted_perms & user.perms;

        // 10. Create session
        let validated = ValidatedUser {
            id: user.id,
            username: user.username,
            perms: granted,
            attributes: user.attributes,
        };
        let client_id_typed = ClientId::from_uuid(client.id);
        let (session, refresh_secret) = self
            .sessions
            .create(&validated, client_id_typed, ip, user_agent)
            .await?;

        let session_id = SessionId::from_uuid(session.id);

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

    pub async fn handle_refresh_token(
        &self,
        refresh_token: &str,
        client_id: ClientId,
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

        // 3. Validate client (must be active)
        let _ = self
            .clients
            .validate_for_token(refresh_payload.client_id, tenant_id, None)
            .await?;

        // 4. Load session projection
        let check = self
            .sessions
            .find_for_refresh(refresh_payload.tenant_id, refresh_payload.session_id)
            .await?;

        // 5. Rotate — verify secret + extend + rotate, returns new secret
        let old_secret = SessionSecret::from_bytes(refresh_payload.secret);
        let new_secret = self.sessions.refresh(&check, &old_secret).await?;

        // 6. Re-validate user if present
        if let Some(user_id) = refresh_payload.user_id {
            let _ = self
                .users
                .validate_by_id(user_id, refresh_payload.tenant_id, None)
                .await?;
        }

        // 7. Load fresh session to build attributes + perms
        let session = self
            .sessions
            .find_by_id(refresh_payload.tenant_id, refresh_payload.session_id)
            .await?;

        let perms = PermMask::from_bytes(session.perms);
        let attrs = Attributes {
            tenant_id: TenantId::new(session.tenant_id as u32),
            region: Region::try_from(session.region as u8).unwrap_or(Region::Unknown),
            trust_level: TrustLevel::try_from(session.trust_level as u8)
                .unwrap_or(TrustLevel::Guest),
            flags: Flags(session.flags as u16),
            _reserved: 0,
        };

        // 8. Issue new pair
        let access = self.tokens.generate_access(
            refresh_payload.user_id,
            refresh_payload.client_id,
            refresh_payload.session_id,
            perms,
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
            perms,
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
        let perms = PermMask::from_bytes(client.perms);

        // 3. Session without user
        let (session, refresh_secret) = self
            .sessions
            .create_for_client(client_id, attrs, perms, ip, user_agent)
            .await?;

        let session_id = SessionId::from_uuid(session.id);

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
pub enum AuthorizeOutcome {
    RedirectToLogin { packed: String },
    RedirectToContinue { packed: String },
}

impl OAuth2Service {
    /// `/authorize` — первый вызов.
    ///
    /// 1. Проверяет клиента.
    /// 2. Создаёт `PackedAuthorizeState` + `auth_secret` cookie.
    /// 3. Решает: нужен ли `/login`, или можно сразу в `/authorize/continue`.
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

        // 2. Генерируем StateSecret + PackedAuthorizeState
        let secret = StateSecret::try_rand()?;

        let attrs = Attributes {
            tenant_id,
            region: Region::Unknown,
            trust_level: TrustLevel::User,
            flags: Flags(0),
            _reserved: 0,
        };

        let mut auth_state = PackedAuthorizeState::new(params, &secret)?;

        // 3. Решаем по prompt
        let prompt = auth_state.prompt;

        match prompt {
            // prompt=none: запрещено показывать UI
            lib_auth::Prompt::None => {
                let Some(ctx) = ctx else {
                    return Err(Error::Auth(lib_auth::errors::MissingError::Cookie.into()));
                };
                let Some(user_id) = ctx.user_id() else {
                    return Err(Error::Auth(lib_auth::errors::MissingError::UserId.into()));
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

        // 4. Устанавливаем cookie + packed
        cookie::set_auth_secret(cookies, &secret);
        let packed = auth_state.pack(&self.crypto)?;

        // 5. Если user_id нет — на /login
        if auth_state.user_id().is_none() {
            return Ok(AuthorizeOutcome::RedirectToLogin { packed });
        }

        // 6. Если require_consent и не confirmed — на /authorize/continue
        //    (решение о consent принимает /authorize/continue)
        Ok(AuthorizeOutcome::RedirectToContinue { packed })
    }
}

// =============================================================
// handle_continue
// =============================================================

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

// =============================================================
// Tests
// =============================================================

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::Utc;
    use grapple_db::redis::Client as RedisClient;
    use grapple_utils::envs;
    use lib_auth::{ClientSecret, CodeChallengeMethod, CodeVerifier, GrantType};
    use lib_crypto::{random::TryRandom, sym::StateCrypto};
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
        uuid,
    };
    use lib_sqlx::sqlx::PgPool;
    use lib_token::{
        Attributes,
        keystore::{KeyFile, KeyStore, KeyStoreConfig},
    };

    use crate::oauth2::{PackedTokenState, TokenSecret, store_token_secret};
    use crate::services::{
        ClientService, OAuth2Service, SessionService, TokenService, UserService,
    };
    use crate::state::Hashers;
    use crate::{
        db::models::{
            client::DbClient, role::DbRole, tenant::DbTenant, user::DbUser, user_roles::DbUserRole,
        },
        service_config,
    };

    // =============================================================
    // Helpers
    // =============================================================

    async fn make_tenant(pool: &PgPool, subdomain: &str) -> TenantId {
        let id = DbTenant::insert(
            pool,
            DbTenant {
                id: 0,
                subdomain: subdomain.into(),
                name: subdomain.into(),
                owner_id: None,
                is_deleted: false,
                created_at: Utc::now(),
                updated_at: None,
            },
        )
        .await
        .unwrap();
        TenantId::new(id as u32)
    }

    async fn make_client(
        pool: &PgPool,
        tenant: TenantId,
        is_private: bool,
        secret_hash: Option<String>,
        secret_salt: Option<uuid::Uuid>,
    ) -> ClientId {
        let id = DbClient::insert(
            pool,
            DbClient {
                tenant_id: tenant.as_u32() as i64,
                id: uuid::Uuid::nil(),
                perms: PermMask::all().to_bytes(),
                is_private,
                require_consent: false,
                is_active: true,
                app_name: "test".into(),
                description: None,
                base_url: None,
                website_url: None,
                redirect_uris: vec!["https://example.com/cb".into()],
                allowed_subdomains: vec![],
                developer_id: None,
                secret_hash,
                secret_salt,
                created_at: Utc::now(),
                created_by: uuid::Uuid::nil(),
                updated_at: None,
                updated_by: None,
            },
        )
        .await
        .unwrap();
        ClientId::from_uuid(id)
    }

    async fn make_user(pool: &PgPool, tenant: TenantId) -> UserId {
        let id = DbUser::insert(
            pool,
            DbUser {
                tenant_id: tenant.as_u32() as i64,
                id: uuid::Uuid::nil(),
                username: "alice".into(),
                emails: vec![],
                region: Region::Europe as i16,
                trust_level: TrustLevel::User as i16,
                flags: 0,
                is_active: true,
                is_deleted: false,
                pwd_hash: None,
                pwd_salt: None,
                created_at: Utc::now(),
                updated_at: None,
                deleted_at: None,
                deleted_by: None,
            },
        )
        .await
        .unwrap();
        UserId::from_uuid(id)
    }

    async fn link_role(
        pool: &PgPool,
        tenant: TenantId,
        user: UserId,
        role_perms: u128,
    ) -> uuid::Uuid {
        let role_id = DbRole::insert(
            pool,
            DbRole {
                tenant_id: tenant.as_u32() as i64,
                id: uuid::Uuid::nil(),
                title: format!("role-{}", uuid::Uuid::now_v7()),
                description: None,
                perms: role_perms.to_le_bytes(),
                created_at: Utc::now(),
                created_by: uuid::Uuid::nil(),
                updated_at: None,
                updated_by: None,
            },
        )
        .await
        .unwrap();

        DbUserRole::insert(
            pool,
            DbUserRole {
                tenant_id: tenant.as_u32() as i64,
                user_id: user.as_uuid(),
                role_id,
                created_at: Utc::now(),
                created_by: uuid::Uuid::nil(),
                updated_at: None,
                updated_by: None,
            },
        )
        .await
        .unwrap();

        role_id
    }

    async fn make_service(pool: PgPool, redis: Arc<RedisClient>) -> OAuth2Service {
        use ed25519_dalek::SigningKey;
        use rand::RngExt;

        let tmp = tempfile::tempdir().unwrap();

        let mut keys = Vec::new();
        for id in [
            crate::consts::key_id::ACCESS,
            crate::consts::key_id::REFRESH,
            crate::consts::key_id::ID,
            crate::consts::key_id::CSRF,
            crate::consts::key_id::TMP,
        ] {
            let mut seed = [0u8; 32];
            lib_crypto::random::rng().fill(&mut seed);
            let signing_key = SigningKey::from_bytes(&seed);
            let pub_key = signing_key.verifying_key();

            keys.push((
                id,
                KeyFile::new()
                    .with_public_loaded(pub_key.to_bytes())
                    .with_private_loaded(signing_key.to_bytes()),
            ));
        }

        let ks = Arc::new(
            KeyStore::from_config(KeyStoreConfig {
                keys_dir: tmp.path().into(),
                keys,
            })
            .await
            .unwrap(),
        );

        let hashers = Hashers::from_config().unwrap();
        let users = Arc::new(UserService::new(pool.clone(), hashers.pwd.clone()));
        let clients = Arc::new(ClientService::new(
            pool.clone(),
            hashers.client_secret.clone(),
        ));
        let sessions = Arc::new(SessionService::new(pool.clone()));
        let tokens = Arc::new(TokenService::new(ks));
        let crypto = StateCrypto::random();

        OAuth2Service::new(users, clients, sessions, tokens, redis, crypto)
    }

    // =============================================================
    // authorization_code
    // =============================================================

    #[sqlx::test]
    async fn auth_code_success(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant, false, None, None).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, 0b1011).await;

        let svc = make_service(pool.clone(), redis.clone()).await;

        // Prepare code
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::from_bits(0b1011),
            challenge,
            Attributes {
                tenant_id: tenant,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();

        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        // Exchange
        let resp = svc
            .handle_authorization_code(&code, client, verifier, tenant, None, None)
            .await
            .unwrap();

        assert_eq!(resp.perms.to_bits(), 0b1011);
        assert!(resp.access_token.starts_with("ey") || !resp.access_token.is_empty());
        assert!(!resp.refresh_token.is_empty());
    }

    #[sqlx::test]
    async fn auth_code_tenant_mismatch(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant_a = make_tenant(&pool, "a").await;
        let tenant_b = make_tenant(&pool, "b").await;
        let client = make_client(&pool, tenant_a, false, None, None).await;
        let user_id = make_user(&pool, tenant_a).await;

        let svc = make_service(pool.clone(), redis.clone()).await;
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::all(),
            challenge,
            Attributes {
                tenant_id: tenant_a,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();
        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        let err = svc
            .handle_authorization_code(&code, client, verifier, tenant_b, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Matching(
                lib_auth::errors::MatchingError::TenantIdNotMatching
            ))
        ));
    }

    #[sqlx::test]
    async fn auth_code_client_mismatch(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        let client_a = make_client(&pool, tenant, false, None, None).await;
        let client_b = make_client(&pool, tenant, false, None, None).await;
        let user_id = make_user(&pool, tenant).await;

        let svc = make_service(pool.clone(), redis.clone()).await;
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client_a,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::all(),
            challenge,
            Attributes {
                tenant_id: tenant,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();
        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        let err = svc
            .handle_authorization_code(&code, client_b, verifier, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Matching(
                lib_auth::errors::MatchingError::ClientIdNotMatching
            ))
        ));
    }

    #[sqlx::test]
    async fn auth_code_already_used(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant, false, None, None).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, 0b1011).await;

        let svc = make_service(pool.clone(), redis.clone()).await;
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::all(),
            challenge,
            Attributes {
                tenant_id: tenant,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();
        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        // First exchange — ok
        let _ = svc
            .handle_authorization_code(&code, client, verifier.clone(), tenant, None, None)
            .await
            .unwrap();

        // Second exchange — code is gone from Redis
        let err = svc
            .handle_authorization_code(&code, client, verifier, tenant, None, None)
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
    async fn auth_code_bad_pkce(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant, false, None, None).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, 0b1011).await;

        let svc = make_service(pool.clone(), redis.clone()).await;
        let token_secret = TokenSecret::try_rand().unwrap();
        let (_verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::all(),
            challenge,
            Attributes {
                tenant_id: tenant,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();
        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        // Wrong verifier
        let wrong = CodeVerifier::try_rand().unwrap();
        let err = svc
            .handle_authorization_code(&code, client, wrong, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(
                lib_auth::errors::TokenError::InvalidVerifier
            ))
        ));
    }

    #[sqlx::test]
    async fn auth_code_perms_intersected_with_user(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant, false, None, None).await;
        let user_id = make_user(&pool, tenant).await;
        // User has only 0b0001, client asks 0b1111
        link_role(&pool, tenant, user_id, 0b0001).await;

        let svc = make_service(pool.clone(), redis.clone()).await;
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::from_bits(0b1111),
            challenge,
            Attributes {
                tenant_id: tenant,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();
        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        let resp = svc
            .handle_authorization_code(&code, client, verifier, tenant, None, None)
            .await
            .unwrap();

        // granted = 0b1111 & 0b0001 = 0b0001
        assert_eq!(resp.perms.to_bits(), 0b0001);
    }

    #[sqlx::test]
    async fn auth_code_rejected_when_user_deactivated(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant, false, None, None).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, 0b0001).await;

        let svc = make_service(pool.clone(), redis.clone()).await;
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::all(),
            challenge,
            Attributes {
                tenant_id: tenant,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();
        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        // Deactivate user
        sqlx::query("UPDATE users SET is_active = false WHERE tenant_id = $1 AND id = $2")
            .bind(tenant.as_u32() as i64)
            .bind(user_id.as_uuid())
            .execute(&pool)
            .await
            .unwrap();

        let err = svc
            .handle_authorization_code(&code, client, verifier, tenant, None, None)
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

    #[sqlx::test]
    async fn refresh_token_rotates(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant, false, None, None).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, 0b1011).await;

        let svc = make_service(pool.clone(), redis.clone()).await;

        // Get initial tokens via authorization_code
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::from_bits(0b1011),
            challenge,
            Attributes {
                tenant_id: tenant,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();
        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        let first = svc
            .handle_authorization_code(&code, client, verifier, tenant, None, None)
            .await
            .unwrap();

        // Refresh
        let second = svc
            .handle_refresh_token(&first.refresh_token, client, tenant, None, None)
            .await
            .unwrap();

        // New refresh token differs
        assert_ne!(first.refresh_token, second.refresh_token);
        assert_eq!(first.session_id, second.session_id);
        assert_eq!(first.perms, second.perms);
    }

    #[sqlx::test]
    async fn refresh_token_replay_is_compromised(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant, false, None, None).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, 0b1011).await;

        let svc = make_service(pool.clone(), redis.clone()).await;
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::from_bits(0b1011),
            challenge,
            Attributes {
                tenant_id: tenant,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();
        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        let first = svc
            .handle_authorization_code(&code, client, verifier, tenant, None, None)
            .await
            .unwrap();

        // First refresh — ok
        let _ = svc
            .handle_refresh_token(&first.refresh_token, client, tenant, None, None)
            .await
            .unwrap();

        // Replay old refresh — compromised
        let err = svc
            .handle_refresh_token(&first.refresh_token, client, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Session(
                lib_auth::errors::SessionError::Compromised
            ))
        ));
    }

    #[sqlx::test]
    async fn refresh_token_tenant_mismatch(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant_a = make_tenant(&pool, "a").await;
        let tenant_b = make_tenant(&pool, "b").await;
        let client = make_client(&pool, tenant_a, false, None, None).await;
        let user_id = make_user(&pool, tenant_a).await;
        link_role(&pool, tenant_a, user_id, 0b1011).await;

        let svc = make_service(pool.clone(), redis.clone()).await;
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::all(),
            challenge,
            Attributes {
                tenant_id: tenant_a,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();
        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        let first = svc
            .handle_authorization_code(&code, client, verifier, tenant_a, None, None)
            .await
            .unwrap();

        let err = svc
            .handle_refresh_token(&first.refresh_token, client, tenant_b, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Matching(
                lib_auth::errors::MatchingError::TenantIdNotMatching
            ))
        ));
    }

    #[sqlx::test]
    async fn refresh_token_client_mismatch(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        let client_a = make_client(&pool, tenant, false, None, None).await;
        let client_b = make_client(&pool, tenant, false, None, None).await;
        let user_id = make_user(&pool, tenant).await;
        link_role(&pool, tenant, user_id, 0b1011).await;

        let svc = make_service(pool.clone(), redis.clone()).await;
        let token_secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client_a,
            user_id,
            lib_auth::RedirectUri::from_str("https://example.com/cb"),
            PermMask::all(),
            challenge,
            Attributes {
                tenant_id: tenant,
                region: Region::Europe,
                trust_level: TrustLevel::User,
                flags: Flags(0),
                _reserved: 0,
            },
            &token_secret,
        )
        .unwrap();
        let code = state.pack(svc.crypto()).unwrap();
        store_token_secret(&redis, &state.nonce, &token_secret)
            .await
            .unwrap();

        let first = svc
            .handle_authorization_code(&code, client_a, verifier, tenant, None, None)
            .await
            .unwrap();

        let err = svc
            .handle_refresh_token(&first.refresh_token, client_b, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Matching(
                lib_auth::errors::MatchingError::ClientIdNotMatching
            ))
        ));
    }

    // =============================================================
    // client_credentials
    // =============================================================

    #[sqlx::test]
    async fn client_credentials_success(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;

        let hashers = Hashers::from_config().unwrap();
        let client_secret = ClientSecret::try_rand().unwrap();
        let content = grapple_pwd::ContentToHash::with_random_salt(
            lib_protocol::bytes::Bytes::copy_from_slice(client_secret.as_ref()),
        );
        let salt = content.salt;
        let secret_hash = hashers.client_secret.hash(content).await.unwrap();

        let client = make_client(&pool, tenant, true, Some(secret_hash), salt).await;

        let svc = make_service(pool.clone(), redis.clone()).await;

        let resp = svc
            .handle_client_credentials(client, &client_secret, tenant, None, None)
            .await
            .unwrap();

        assert!(resp.access_token.len() > 0);
        assert!(resp.refresh_token.len() > 0);
        // client has PermMask::all() in make_client
        assert_eq!(resp.perms.to_bits(), PermMask::all().to_bits());
    }

    #[sqlx::test]
    async fn client_credentials_wrong_secret(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;

        let hashers = Hashers::from_config().unwrap();
        let real_secret = ClientSecret::try_rand().unwrap();
        let content = grapple_pwd::ContentToHash::with_random_salt(
            lib_protocol::bytes::Bytes::copy_from_slice(real_secret.as_ref()),
        );
        let salt = content.salt;
        let secret_hash = hashers.client_secret.hash(content).await.unwrap();

        let client = make_client(&pool, tenant, true, Some(secret_hash), salt).await;

        let svc = make_service(pool.clone(), redis.clone()).await;

        let wrong = ClientSecret::try_rand().unwrap();
        let err = svc
            .handle_client_credentials(client, &wrong, tenant, None, None)
            .await
            .unwrap_err();

        println!("HERE");

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(
                lib_auth::errors::TokenError::ClientSecretNotSet
            ))
        ));
    }

    #[sqlx::test]
    async fn client_credentials_public_client_rejected(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        let client = make_client(&pool, tenant, false, None, None).await;

        let svc = make_service(pool.clone(), redis.clone()).await;

        let secret = ClientSecret::try_rand().unwrap();
        let err = svc
            .handle_client_credentials(client, &secret, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(
                lib_auth::errors::TokenError::ClientNotPrivate
            ))
        ));
    }

    #[sqlx::test]
    async fn client_credentials_confidential_no_secret(pool: PgPool) {
        let redis = Arc::new(RedisClient::default().await.unwrap());

        let tenant = make_tenant(&pool, "t1").await;
        // private client, but no secret_hash in DB
        let client = make_client(&pool, tenant, true, None, None).await;

        let svc = make_service(pool.clone(), redis.clone()).await;

        let secret = ClientSecret::try_rand().unwrap();
        let err = svc
            .handle_client_credentials(client, &secret, tenant, None, None)
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            crate::Error::Auth(lib_auth::Error::Token(
                lib_auth::errors::TokenError::ClientSecretNotSet
            ))
        ));
    }
}
