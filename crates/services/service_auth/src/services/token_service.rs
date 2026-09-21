use std::sync::Arc;

use chrono::Utc;
// src/services/token_service.rs
use lib_web::{
    auth::{
        errors::TokenError,
        token::{
            keystore::KeyStore,
            payload::{AccessPayload, Payload, RefreshPayload},
            Attributes, Token,
        },
    },
    protocol::{
        identifiers::{ClientId, IdUuid, KeyId, SessionId, TenantId, TokenId, UserId},
        PermMask,
    },
    Error, Result,
};

use crate::{
    consts::{ACCESS_TOKEN_KEY_ID, REFRESH_TOKEN_KEY_ID},
    service_config,
};

#[derive(Clone)]
pub struct TokenService {
    ks: Arc<KeyStore>,
}

impl TokenService {
    pub fn new(ks: Arc<KeyStore>) -> Self {
        Self { ks }
    }

    /// Generate access token
    pub fn generate_access_token(
        &self,
        user_id: Option<UserId>,
        client_id: ClientId,
        session_id: SessionId,
        perms: PermMask,
        attributes: Attributes,
    ) -> Result<String> {
        let payload = AccessPayload::new(
            Utc::now().timestamp() + service_config().ACCESS_TOKEN_DURATION_SEC as i64,
            user_id,
            session_id,
            client_id,
            perms,
            TokenId::now_v7(),
            attributes,
        );

        self.ks
            .sign_token(KeyId(ACCESS_TOKEN_KEY_ID), payload)
            .map(|t| t.to_base64())
            .map_err(Error::from)
    }

    /// Generate refresh token
    pub fn generate_refresh_token(
        &self,
        user_id: Option<UserId>,
        client_id: ClientId,
        session_id: SessionId,
        tenant_id: TenantId,
        secret: [u8; 32],
    ) -> Result<String> {
        let payload = RefreshPayload::new(
            Utc::now().timestamp() + service_config().REFRESH_TOKEN_DURATION_SEC as i64,
            user_id,
            session_id,
            client_id,
            tenant_id,
            secret,
        );

        self.ks
            .sign_token(KeyId(REFRESH_TOKEN_KEY_ID), payload)
            .map(|t| t.to_base64())
            .map_err(Error::from)
    }

    /// Verify refresh token
    pub fn verify_refresh_token(&self, token: &str) -> Result<RefreshPayload> {
        let token = Token::from_base64(token)?;
        let payload = self.ks.verify_token(&token)?;

        match payload {
            Payload::Refresh(payload) => Ok(payload),
            _ => Err(Error::OAuth2(TokenError::InvalidRefreshToken.into())),
        }
    }
}
