use lib_web::{
    auth::{
        errors::{MatchingError, SessionError, TokenError},
        token::{Attributes, TokenResponse},
        ClientSecret, CodeVerifier, TokenType,
    },
    core::ctx::Ctx,
    protocol::{
        identifiers::{ClientId, IdUuid, SessionId, TenantId},
        Flags, Region, TrustLevel,
    },
    Error, Result,
};

use crate::{
    models::auth::token::{PackedTokenState, TokenSecret},
    service_config,
    services::{ClientService, RedisService, SessionService, TokenService, UserService},
};

#[derive(Clone)]
pub struct OAuth2Service {
    user_service: UserService,
    client_service: ClientService,
    session_service: SessionService,
    token_service: TokenService,
    redis_service: RedisService,
}

impl OAuth2Service {
    pub fn new(
        user_service: UserService,
        client_service: ClientService,
        session_service: SessionService,
        token_service: TokenService,
        redis_service: RedisService,
    ) -> Self {
        Self {
            user_service,
            client_service,
            session_service,
            token_service,
            redis_service,
        }
    }

    /// Handle authorization code grant
    pub async fn handle_authorization_code(
        &self,
        code: &str,
        client_id: ClientId,
        code_verifier: Option<CodeVerifier>,
        tenant_id: TenantId,
    ) -> Result<TokenResponse> {
        // 1. Unpack token state
        let token_state = PackedTokenState::unpack(code)
            .map_err(|_| Error::OAuth2(TokenError::InvalidCode.into()))?;

        // 2. Verify state and tenant
        if token_state.attributes.tenant_id != tenant_id {
            return Err(Error::OAuth2(MatchingError::TenantIdNotMatching.into()));
        }

        // 2. Verify state and client_id
        if token_state.client_id != client_id {
            return Err(Error::OAuth2(MatchingError::ClientIdNotMatching.into()));
        }

        let Some(token_secret) = self
            .redis_service
            .get_del_token_secret(token_state.nonce.as_bytes())
            .await?
        else {
            return Err(Error::OAuth2(TokenError::CodeExpired.into()));
        };

        let token_secret = TokenSecret::from_secret(token_secret);

        // Check token state hash
        token_state.check(&token_secret)?;

        // 3. Verify client
        _ = self
            .client_service
            .validate_for_token(token_state.client_id, tenant_id, None)
            .await?;

        // 4. Verify PKCE
        if let Some(verifier) = code_verifier {
            if !token_state.verify_code_verifier(&verifier) {
                return Err(Error::OAuth2(TokenError::InvalidVerifier.into()));
            }
        }

        // 5. Create session
        let ctx = Ctx::builder()
            .session_id(SessionId::now_v7())
            .user_id(token_state.user_id)
            .client_id(token_state.client_id)
            .attributes(token_state.attributes)
            .perms(token_state.granted_perms)
            .build()?;

        let (session, refresh_secret) = self.session_service.create(&ctx, None, None).await?;

        // 6. Generate tokens
        let access_token = self.token_service.generate_access_token(
            Some(token_state.user_id),
            token_state.client_id,
            session.id,
            token_state.granted_perms,
            token_state.attributes,
        )?;

        let refresh_token = self.token_service.generate_refresh_token(
            Some(token_state.user_id),
            token_state.client_id,
            session.id,
            token_state.attributes.tenant_id,
            refresh_secret,
        )?;

        Ok(TokenResponse {
            access_token,
            refresh_token,
            token_type: TokenType::Bearer,
            expires_in: service_config().ACCESS_TOKEN_DURATION_SEC,
            session_id: session.id,
            id_token: None,
            nonce: None,
            perms: token_state.granted_perms,
        })
    }

    /// Handle refresh token grant
    pub async fn handle_refresh_token(
        &self,
        refresh_token_str: &str,
        client_id: ClientId,
        tenant_id: TenantId,
    ) -> Result<TokenResponse> {
        // 1. Verify refresh token
        let refresh_payload = self.token_service.verify_refresh_token(refresh_token_str)?;

        // 2. Verify client and tenant
        if refresh_payload.client_id != client_id {
            return Err(Error::OAuth2(MatchingError::ClientIdNotMatching.into()));
        }

        if refresh_payload.tenant_id != tenant_id {
            return Err(Error::OAuth2(MatchingError::TenantIdNotMatching.into()));
        }

        let client = self
            .client_service
            .validate_for_token(refresh_payload.client_id, tenant_id, None)
            .await?;

        // 3. Find and validate session
        let mut session = self
            .session_service
            .find_by_id_and_tenant(refresh_payload.session_id, refresh_payload.tenant_id)
            .await?;

        // Проверяем валидность сессии
        if !session.is_valid() {
            return Err(Error::OAuth2(SessionError::Invalidated.into()));
        }

        if session.client_id != client.id {
            return Err(Error::OAuth2(MatchingError::ClientIdNotMatching.into()));
        }

        if session.user_id != refresh_payload.user_id {
            return Err(Error::OAuth2(MatchingError::UserIdNotMatching.into()));
        }

        // 4. Verify refresh token secret
        if !session.verify_refresh_token(&refresh_payload.secret) {
            session.revoke();
            self.session_service.update(&session).await?;
            return Err(Error::OAuth2(SessionError::Compromised.into()));
        }

        // Обновляем атрибуты (если сессия валидна и не скомпрометирована)
        if let Some(user_id) = refresh_payload.user_id {
            let current_user = self
                .user_service
                .validate_by_id(user_id, refresh_payload.tenant_id, None)
                .await?;

            let current_attrs = UserService::attributes_from_user(&current_user);
            let session_attrs = session.attributes();

            if current_attrs.region != session_attrs.region
                || current_attrs.trust_level != session_attrs.trust_level
                || current_attrs.flags != session_attrs.flags
            {
                session.region = current_attrs.region.into();
                session.trust_level = current_attrs.trust_level.into();
                session.flags = current_attrs.flags.into();
                self.session_service.update(&session).await?;
            }
        }

        // 5. Rotate refresh token
        let new_refresh_secret = session.rotate_refresh_token();
        let session = self.session_service.refresh(session).await?;

        // 6. Generate new tokens
        let attributes = session.attributes();
        let perms = session.perms_mask();

        let access_token = self.token_service.generate_access_token(
            refresh_payload.user_id,
            refresh_payload.client_id,
            refresh_payload.session_id,
            perms,
            attributes,
        )?;

        let new_refresh_token = self.token_service.generate_refresh_token(
            refresh_payload.user_id,
            refresh_payload.client_id,
            refresh_payload.session_id,
            attributes.tenant_id,
            new_refresh_secret,
        )?;

        Ok(TokenResponse {
            access_token,
            refresh_token: new_refresh_token,
            token_type: TokenType::Bearer,
            expires_in: service_config().ACCESS_TOKEN_DURATION_SEC,
            session_id: refresh_payload.session_id,
            id_token: None,
            nonce: None,
            perms,
        })
    }

    /// Handle client credentials grant
    pub async fn handle_client_credentials(
        &self,
        client_id: ClientId,
        client_secret: ClientSecret,
        tenant_id: TenantId,
    ) -> Result<TokenResponse> {
        // 1. Validate client
        let client = self
            .client_service
            .validate_for_token(client_id, tenant_id, Some(client_secret))
            .await?;

        // 2. Create session for client
        let attributes = Attributes {
            tenant_id: client.tenant_id,
            region: Region::Unknown,
            trust_level: TrustLevel::User,
            flags: Flags(0),
            _reserved: 0,
        };

        let ctx = Ctx::builder()
            .session_id(SessionId::now_v7())
            .client_id(client.id)
            .attributes(attributes)
            .perms(client.perms_mask())
            .build()?;

        let (session, refresh_secret) = self.session_service.create(&ctx, None, None).await?;

        // 3. Generate tokens
        let perms = client.perms_mask();
        let access_token = self
            .token_service
            .generate_access_token(None, client.id, session.id, perms, attributes)?;

        let refresh_token = self.token_service.generate_refresh_token(
            None,
            client.id,
            session.id,
            attributes.tenant_id,
            refresh_secret,
        )?;

        Ok(TokenResponse {
            access_token,
            refresh_token,
            token_type: TokenType::Bearer,
            expires_in: service_config().ACCESS_TOKEN_DURATION_SEC,
            session_id: session.id,
            id_token: None,
            nonce: None,
            perms,
        })
    }
}
