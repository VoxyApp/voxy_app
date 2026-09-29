//! OAuth2 flow orchestrator.
//!
//! Фасад над `UserService`, `ClientService`, `SessionService`, `TokenService`.
//! Инкапсулирует три grant type:
//!
//! - `authorization_code` — обмен кода на токены (PKCE обязателен).
//! - `refresh_token` — ротация refresh-токена (compromise detection в `SessionService`).
//! - `client_credentials` — server-to-server, без user.
//!
//! Все проверки state — в `PackedTokenState::validate` /
//! `PackedAuthorizeState::validate*`. Здесь — только оркестрация.

#[cfg(test)]
mod tests;

use grapple_db::redis::Client as RedisClient;
use lib_auth::{
    ClientSecret, CodeVerifier, TokenType,
    errors::{MatchingError, TokenError},
    token::TokenResponse,
};
use lib_crypto::sym::StateCrypto;
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, TenantId},
};
use lib_token::Attributes;
use std::sync::Arc;
use tower_cookies::Cookies;

use crate::{
    config::service_config,
    ctx::Ctx,
    error::{Error, Result},
    oauth2::{
        AuthorizeFirstParams, PackedAuthorizeState, PackedTokenState, SessionSecret, StateSecret,
        TokenSecret,
        expectations::{
            AuthorizeExpectations, AuthorizeRequestExpectations, AuthorizeUserExpectations,
            SessionExpectations, TokenExpectations,
        },
        store_token_secret, take_token_secret,
    },
    services::{ClientService, SessionService, TokenService, UserService, ValidatedUser},
    web::cookie,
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

    pub fn crypto(&self) -> &StateCrypto {
        &self.crypto
    }

    // =========================================================
    // authorization_code
    // =========================================================

    /// Обменять `code` на пару access/refresh.
    ///
    /// Все проверки code — в `PackedTokenState::validate`.
    /// Здесь: unpack → Redis GETDEL → validate → бизнес-логика.
    pub async fn handle_authorization_code(
        &self,
        code: &str,
        client_id: ClientId,
        client_secret: Option<&[u8]>,
        code_verifier: CodeVerifier,
        tenant_id: TenantId,
    ) -> Result<TokenResponse> {
        // 1. Unpack — единственное, что не входит в validate.
        let token_state = PackedTokenState::unpack(code, &self.crypto)
            .map_err(|_| Error::Auth(TokenError::InvalidCode.into()))?;

        // 2. Достать одноразовый secret из Redis (GETDEL).
        let token_secret = take_token_secret(&self.redis, &token_state.nonce)
            .await?
            .ok_or_else(|| Error::Auth(TokenError::CodeExpired.into()))?;

        // 3. ВСЕ проверки — одним вызовом: exp, hash, tenant, client, PKCE.
        token_state.validate(
            &token_secret,
            TokenExpectations {
                tenant_id,
                client_id,
                code_verifier: &code_verifier,
            },
        )?;

        // 4. Бизнес-логика. Tenant уже проверен — используем напрямую.
        let client = self
            .clients
            .validate_for_token(client_id, tenant_id, client_secret)
            .await?;

        let user = self
            .users
            .validate_by_id(token_state.user_id, tenant_id)
            .await?;

        // Defense in depth: пересекаем всё.
        let granted = token_state.granted_perms & client.perms & user.perms;

        let validated = ValidatedUser {
            id: user.id,
            username: user.username,
            perms: granted,
            attributes: user.attributes,
        };
        let (session, refresh_secret) = self.sessions.create(&validated, client.id).await?;

        let session_id = session.id;

        let access = self.tokens.generate_access(
            Some(user.id),
            client.id,
            session_id,
            granted,
            user.attributes,
        )?;

        let refresh = self.tokens.generate_refresh(
            Some(user.id),
            client.id,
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
            perms: granted,
            expires_in: service_config().ACCESS_TOKEN_DURATION_SEC,
        })
    }

    // =========================================================
    // refresh_token
    // =========================================================

    /// Обменять `refresh_token` на новую пару access/refresh.
    ///
    /// Валидация сессии — в `SessionRefreshCheck::validate` (через
    /// `SessionService::refresh`).
    pub async fn handle_refresh_token(
        &self,
        refresh_token: &str,
        client_id: ClientId,
        client_secret: Option<&[u8]>,
        tenant_id: TenantId,
    ) -> Result<TokenResponse> {
        // 1. Verify refresh token signature + type.
        let refresh_payload = self.tokens.verify_refresh(refresh_token)?;

        // 2. Client / tenant match — сразу, чтобы не ходить в БД зря.
        if refresh_payload.client_id != client_id {
            return Err(Error::Auth(MatchingError::ClientIdNotMatching.into()));
        }
        if refresh_payload.tenant_id != tenant_id {
            return Err(Error::Auth(MatchingError::TenantIdNotMatching.into()));
        }

        // 3. Validate client (must be active; confidential — с секретом).
        let client = self
            .clients
            .validate_for_token(client_id, tenant_id, client_secret)
            .await?;

        // 4. Load session projection (для verify + rotate).
        let check = self
            .sessions
            .find_for_refresh(tenant_id, refresh_payload.session_id)
            .await?;

        // 5. Пересчитать актуальные perms ДО refresh.
        //
        // Пересекаем с `check.perms` (тем, что было в сессии при первичной
        // выдаче), чтобы refresh не мог расширить права юзера/клиента
        // задним числом. По OAuth 2.1 refresh выдаёт НЕ больше, чем изначальный grant.
        let user_perms = if let Some(user_id) = refresh_payload.user_id {
            self.users.validate_by_id(user_id, tenant_id).await?.perms
        } else {
            PermMask::all()
        };

        let new_perms = client.perms & user_perms & check.perms;

        // 6. Rotate — все проверки внутри SessionService::refresh.
        let old_secret = SessionSecret::from_bytes(refresh_payload.secret);
        let new_secret = self
            .sessions
            .refresh(
                &check,
                &old_secret,
                new_perms,
                SessionExpectations {
                    tenant_id,
                    client_id: refresh_payload.client_id,
                    user_id: refresh_payload.user_id,
                },
            )
            .await?;

        // 7. Load fresh session (attrs + уже обновлённый perms в БД).
        let session = self
            .sessions
            .find_by_id(tenant_id, refresh_payload.session_id)
            .await?;

        let attrs = Attributes {
            tenant_id: session.tenant_id(),
            region: session.region(),
            trust_level: session.trust_level(),
            flags: session.flags(),
            _reserved: 0,
        };

        // 8. Issue new pair.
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
            tenant_id,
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
    ) -> Result<TokenResponse> {
        let client = self
            .clients
            .validate_for_token(client_id, tenant_id, Some(client_secret.as_ref()))
            .await?;

        let attrs = Attributes {
            tenant_id,
            region: Region::Unknown,
            trust_level: TrustLevel::User,
            flags: Flags(0),
            _reserved: 0,
        };

        let (session, refresh_secret) = self
            .sessions
            .create_for_client(client_id, attrs, client.perms)
            .await?;

        let session_id = session.id;

        let access =
            self.tokens
                .generate_access(None, client_id, session_id, client.perms, attrs)?;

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
            perms: client.perms,
            expires_in: service_config().ACCESS_TOKEN_DURATION_SEC,
        })
    }

    // =========================================================
    // handle_authorize_first
    // =========================================================

    /// `/authorize` — первый вызов.
    pub async fn handle_authorize_first(
        &self,
        params: AuthorizeFirstParams,
        tenant_id: TenantId,
        ctx: Option<Ctx>,
        cookies: &Cookies,
    ) -> Result<AuthorizeOutcome> {
        // 1. Валидируем клиента (tenant + redirect_uri).
        let redirect_uri_str = params.redirect_uri.as_str()?;
        let client = self
            .clients
            .validate_for_authorize(params.client_id, tenant_id, redirect_uri_str)
            .await?;

        // 2. Клиент не может запросить больше, чем ему разрешено.
        if let Some(requested) = params.perms {
            if !client.perms.has_all_mask(requested) {
                return Err(Error::Auth(
                    lib_auth::errors::AuthorizeError::InsufficientClientPermissions.into(),
                ));
            }
        }

        // 3. Генерируем StateSecret + PackedAuthorizeState.
        let secret = StateSecret::try_rand()?;
        let mut auth_state = PackedAuthorizeState::new(params, tenant_id, &secret)?;

        // 5. Решаем по prompt.
        match auth_state.prompt {
            lib_auth::Prompt::None => {
                let Some(ctx) = ctx else {
                    return Ok(AuthorizeOutcome::RedirectToClientError(
                        OidcErrorRedirect::new(
                            auth_state.redirect_uri.clone(),
                            "login_required",
                            Some("Authentication required but prompt=none was requested"),
                            &auth_state.original_state,
                        ),
                    ));
                };

                ctx.validate_tenant(tenant_id).map_err(Error::CtxError)?;

                let Some(user_id) = ctx.user_id() else {
                    return Ok(AuthorizeOutcome::RedirectToClientError(
                        OidcErrorRedirect::new(
                            auth_state.redirect_uri.clone(),
                            "login_required",
                            None,
                            &auth_state.original_state,
                        ),
                    ));
                };

                let user = match self.users.validate_by_id(user_id, tenant_id).await {
                    Ok(u) => u,
                    Err(e) => {
                        // prompt=none → всё, что требует вмешательства юзера,
                        // возвращается как OIDC-ошибка в redirect_uri, не как HTTP-ошибка.
                        tracing::warn!(
                            error = ?e,
                            user_id = %user_id,
                            "authorize_first prompt=none: user validation failed",
                        );
                        return Ok(AuthorizeOutcome::RedirectToClientError(
                            OidcErrorRedirect::new(
                                auth_state.redirect_uri.clone(),
                                "login_required",
                                Some("User is not eligible for silent authentication"),
                                &auth_state.original_state,
                            ),
                        ));
                    }
                };

                auth_state = auth_state.with_user(user.id, user.perms, user.attributes, &secret)?;
            }

            lib_auth::Prompt::Login => {
                // Если есть активный ctx с session_id — отзываем серверную сессию.
                if let Some(ctx) = ctx {
                    if let Err(e) = self
                        .sessions
                        .invalidate_for_reauth(tenant_id, ctx.session_id())
                        .await
                    {
                        // Не блокируем flow — юзер всё равно пойдёт логиниться заново.
                        // Но логируем, чтобы видеть проблемы с БД/Redis.
                        tracing::warn!(
                            error = ?e,
                            session_id = %ctx.session_id(),
                            "prompt=login: failed to revoke previous session",
                        );
                    }
                }

                // prompt=login — принудительная переаутентификация.
                // Удаляем текущую cookie access_token, чтобы middleware
                // не подхватил старую сессию, если юзер вернётся на /authorize.
                cookie::remove_access_token(cookies);
                cookie::remove_refresh_token(cookies);

                cookie::set_auth_secret(cookies, &secret);
                let packed = auth_state.pack(&self.crypto)?;
                return Ok(AuthorizeOutcome::RedirectToLogin { packed });
            }

            lib_auth::Prompt::Submit => {
                if let Some(ctx) = ctx {
                    ctx.validate_tenant(tenant_id).map_err(Error::CtxError)?;

                    if let Some(user_id) = ctx.user_id() {
                        let user = self.users.validate_by_id(user_id, tenant_id).await?;

                        auth_state =
                            auth_state.with_user(user.id, user.perms, user.attributes, &secret)?;
                    }
                }
            }
        }

        // 6. Cookie + packed.
        cookie::set_auth_secret(cookies, &secret);
        let packed = auth_state.pack(&self.crypto)?;

        if auth_state.user_id().is_none() {
            return Ok(AuthorizeOutcome::RedirectToLogin { packed });
        }

        Ok(AuthorizeOutcome::RedirectToContinue { packed })
    }

    // =========================================================
    // handle_continue
    // =========================================================

    /// `/authorize/continue` — финализатор flow.
    pub async fn handle_continue(
        &self,
        packed: &str,
        tenant_id: TenantId,
        cookies: &Cookies,
    ) -> Result<ContinueOutcome> {
        // 1. Unpack + cookie.
        let auth_state = PackedAuthorizeState::unpack(packed, &self.crypto)?;
        let secret = cookie::get_auth_secret(cookies)?;

        // 2. Базовые проверки: exp, cookie, tenant.
        auth_state.validate(AuthorizeExpectations {
            tenant_id,
            secret: &secret,
        })?;

        // 3. user обязателен на этом шаге.
        let Some(user_id) = auth_state.user_id() else {
            if auth_state.prompt == lib_auth::Prompt::None {
                return Ok(ContinueOutcome::RedirectToClientError(
                    OidcErrorRedirect::new(
                        auth_state.redirect_uri.clone(),
                        "login_required",
                        None,
                        &auth_state.original_state,
                    ),
                ));
            }
            return Ok(ContinueOutcome::RedirectToLogin {
                packed: packed.to_string(),
            });
        };

        // 4. Дополнительно сверяем user.
        auth_state.validate_with_user(AuthorizeUserExpectations {
            tenant_id,
            secret: &secret,
            user_id,
        })?;

        // 5. Проверяем клиента (актуальность).
        let client = self
            .clients
            .validate_for_authorize(
                auth_state.client_id(),
                tenant_id,
                auth_state.redirect_uri_str()?,
            )
            .await?;

        // 6. require_consent.
        if client.require_consent && !auth_state.is_confirmed() {
            if auth_state.prompt == lib_auth::Prompt::None {
                return Ok(ContinueOutcome::RedirectToClientError(
                    OidcErrorRedirect::new(
                        auth_state.redirect_uri.clone(),
                        "consent_required",
                        Some("Consent is required but prompt=none was requested"),
                        &auth_state.original_state,
                    ),
                ));
            }
            return Ok(ContinueOutcome::RedirectToConfirm {
                packed: packed.to_string(),
            });
        }

        // 7. Всё ок — выдаём код.
        let issued = self.issue_code(auth_state).await?;

        Ok(ContinueOutcome::RedirectToClient {
            redirect_uri: issued.redirect_uri,
            code: issued.code,
            state: issued.state,
        })
    }

    // =========================================================
    // issue_code
    // =========================================================

    pub async fn issue_code(&self, auth_state: PackedAuthorizeState) -> Result<IssuedCode> {
        let user_id = auth_state
            .user_id()
            .ok_or_else(|| Error::Auth(lib_auth::errors::MissingError::UserId.into()))?;

        // 1. Одноразовый TokenSecret.
        let token_secret = TokenSecret::try_rand()?;

        // 2. PackedTokenState.
        let token_state = PackedTokenState::new(
            auth_state.client_id,
            user_id,
            auth_state.redirect_uri.clone(),
            auth_state.granted_perms,
            auth_state.code_challenge.clone(),
            auth_state.attributes,
            &token_secret,
        )?;

        // 3. Pack + store.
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
// Outcomes
// =============================================================

#[derive(Debug)]
pub enum AuthorizeOutcome {
    RedirectToLogin { packed: String },
    RedirectToContinue { packed: String },
    RedirectToClientError(OidcErrorRedirect),
}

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
    RedirectToClientError(OidcErrorRedirect),
}

pub struct IssuedCode {
    pub redirect_uri: lib_auth::RedirectUri,
    pub code: String,
    pub state: String,
}

#[derive(Debug)]
pub struct OidcErrorRedirect {
    pub redirect_uri: lib_auth::RedirectUri,
    pub error: &'static str,
    pub description: Option<&'static str>,
    pub state: String,
}

impl OidcErrorRedirect {
    fn new(
        redirect_uri: lib_auth::RedirectUri,
        error: &'static str,
        description: Option<&'static str>,
        original_state: &lib_auth::State,
    ) -> Self {
        Self {
            redirect_uri,
            error,
            description,
            state: original_state.to_base64(),
        }
    }

    /// Готовый URL для `Redirect::to(...)`.
    pub fn to_url(&self) -> crate::error::Result<String> {
        let mut builder = lib_auth::utils::UriBuilder::new(self.redirect_uri.as_str()?)
            .with_error_str(self.error)
            .with_state_str(&self.state);

        if let Some(desc) = self.description {
            builder = builder.with_error_description_str(desc);
        }

        Ok(builder.build(true))
    }
}
