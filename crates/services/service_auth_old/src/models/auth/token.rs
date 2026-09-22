use crate::crypt::crypto;
use chrono::Utc;
use lib_web::auth::errors::{FormatError, TokenError};
use lib_web::auth::token::Attributes;
use lib_web::auth::{CodeVerifier, RedirectUri};
use lib_web::protocol::rand::{self, Rng};
use lib_web::protocol::Sha256Hash;
use lib_web::{
    auth::{CodeChallenge, Nonce},
    protocol::{
        identifiers::{ClientId, UserId},
        PermMask, Random,
    },
    Error, Result,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackedTokenState {
    // ============ ДАННЫЕ ДЛЯ /TOKEN ============
    pub client_id: ClientId,
    pub user_id: UserId,
    pub redirect_uri: RedirectUri,
    pub granted_perms: PermMask,
    pub code_challenge: Option<CodeChallenge>,
    pub attributes: Attributes,

    // ============ БЕЗОПАСНОСТЬ ============
    pub exp: i64,
    pub token_hash: Sha256Hash,
    pub nonce: Nonce,
}

impl PackedTokenState {
    pub fn new(
        client_id: ClientId,
        user_id: UserId,
        redirect_uri: RedirectUri,
        granted_perms: PermMask,
        code_challenge: Option<CodeChallenge>,
        secret: &TokenSecret,
        attributes: Attributes,
    ) -> Self {
        Self {
            client_id,
            user_id,
            attributes,
            redirect_uri,
            granted_perms,
            code_challenge,
            exp: Utc::now().timestamp() + 60, // 1 минута
            token_hash: secret.hash(),
            nonce: Nonce::rand(),
        }
    }

    pub fn check(&self, secret: &TokenSecret) -> Result<()> {
        if self.is_expired() {
            return Err(Error::OAuth2(TokenError::StateExpired.into()));
        }
        if !self.verify_secret(secret) {
            return Err(Error::OAuth2(FormatError::InvalidAuthSecret.into()));
        }
        Ok(())
    }

    pub fn pack(&self) -> Result<String> {
        crypto().pack(self)
    }

    pub fn unpack(s: &str) -> Result<Self> {
        crypto().unpack(s)
    }

    pub fn is_expired(&self) -> bool {
        self.exp < Utc::now().timestamp()
    }

    pub fn verify_code_verifier(&self, verifier: &CodeVerifier) -> bool {
        if let Some(challenge) = self.code_challenge {
            let calculated = verifier.to_challenge();
            calculated.constant_time_eq(&challenge).into()
        } else {
            true // PKCE не требуется
        }
    }

    pub fn verify_secret(&self, secret: &TokenSecret) -> bool {
        self.token_hash.ct_eq(&secret.hash()).into()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TokenSecret([u8; 32]);

impl TokenSecret {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut bytes);
        Self(bytes)
    }

    pub fn from_secret(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn hash(&self) -> Sha256Hash {
        Sha256Hash::from_secret(&self.0)
    }
}
