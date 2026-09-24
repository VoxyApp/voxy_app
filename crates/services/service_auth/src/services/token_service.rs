//! Token service — sign and verify the 4 token kinds via `lib_token::KeyStore`.
//!
//! All methods are **sync**: Ed25519 sign/verify take ~25-50 µs, way below
//! the threshold where `spawn_blocking` would help. Calling them from an
//! async handler is fine — they won't block the runtime meaningfully.
//!
//! ## Key layout
//!
//! `KeyStore` is initialized in `main.rs` from files in `KEYS_FOLDER`:
//!
//! | Purpose   | `KeyId` | Files                              |
//! |-----------|---------|------------------------------------|
//! | `access`  | 0       | `access_token.key` / `.pub`        |
//! | `refresh` | 1       | `refresh_token.key` / `.pub`       |
//! | `id`      | 2       | `id_token.key` / `.pub`            |
//! | `csrf`    | 3       | `csrf_token.key` / `.pub`          |
//! | `tmp`     | 4       | `tmp_token.key` / `.pub`           |
//!
//! `tmp` is unused for now — reserved for short-lived temp tokens
//! (e.g. two-step authorize flows).

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use lib_crypto::secret::Secret32;
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, IdUuid, SessionId, TenantId, TokenId, UserId},
};
use lib_token::{
    Attributes, Token, UserDataMask,
    keystore::KeyStore,
    payload::{AccessPayload, CsrfPayload, IdPayload, Payload, RefreshPayload},
};

use crate::config::service_config;
use crate::consts::key_id;
use crate::error::{Error, Result};
use crate::oauth2::SessionSecret;

// ---------------------------------------------------------------------------
// Service
// ---------------------------------------------------------------------------

pub struct TokenService {
    ks: Arc<KeyStore>,
}

impl TokenService {
    pub fn new(ks: Arc<KeyStore>) -> Self {
        Self { ks }
    }

    // =====================================================================
    // Generate
    // =====================================================================

    /// Access token — short-lived, carries perms + attributes.
    pub fn generate_access(
        &self,
        user_id: Option<UserId>,
        client_id: ClientId,
        session_id: SessionId,
        perms: PermMask,
        attrs: Attributes,
    ) -> Result<String> {
        let ttl = service_config().ACCESS_TOKEN_DURATION_SEC as i64;

        let payload = AccessPayload::now(ttl, user_id, session_id, client_id, perms, attrs);

        self.sign(key_id::ACCESS, payload)
    }

    /// Refresh token — long-lived, carries the refresh secret that gets
    /// hashed and compared against `sessions.refresh_hash`.
    pub fn generate_refresh(
        &self,
        user_id: Option<UserId>,
        client_id: ClientId,
        session_id: SessionId,
        tenant_id: TenantId,
        refresh_secret: &SessionSecret,
    ) -> Result<String> {
        let ttl = service_config().REFRESH_TOKEN_DURATION_SEC as i64;

        let payload = RefreshPayload::new(
            ttl,
            user_id,
            session_id,
            client_id,
            tenant_id,
            refresh_secret.as_bytes(),
        );

        self.sign(key_id::REFRESH, payload)
    }

    /// ID token — OIDC identity, carries a `UserDataMask` describing what
    /// user info the client is allowed to see.
    pub fn generate_id(
        &self,
        user_id: UserId,
        _client_id: ClientId,
        _session_id: SessionId,
        _attrs: Attributes,
        nonce: Option<u128>,
    ) -> Result<String> {
        let ttl = service_config().ID_TOKEN_DURATION_SEC as i64;

        // Conservative default: name + email + picture.
        // Extended fields require explicit consent, which we don't model yet.
        let mut payload = IdPayload::new(ttl, user_id, UserDataMask::BASIC);
        if let Some(n) = nonce {
            payload = payload.with_nonce(n);
        }

        self.sign(key_id::ID, payload)
    }

    /// CSRF token — very short-lived, bound to a session if provided.
    /// Used to validate form POSTs in the authorize flow.
    pub fn generate_csrf(&self, session_id: Option<SessionId>) -> Result<String> {
        let ttl = service_config().CODE_DURATION_SEC as i64;

        let mut payload = CsrfPayload::new(ttl);
        if let Some(sid) = session_id {
            payload = payload.with_session(sid);
        }

        self.sign(key_id::CSRF, payload)
    }

    // =====================================================================
    // Verify
    // =====================================================================

    /// Verify any token, return the enum `Payload`.
    pub fn verify(&self, token_b64: &str) -> Result<Payload> {
        let token = Token::from_base64(token_b64)?;
        let payload = self.ks.verify_token(&token)?;
        Ok(payload)
    }

    /// Verify and unwrap an access token.
    pub fn verify_access(&self, token_b64: &str) -> Result<AccessPayload> {
        match self.verify(token_b64)? {
            Payload::Access(p) => Ok(p),
            _ => Err(Error::Token(lib_token::Error::InvalidToken(
                "expected access token".into(),
            ))),
        }
    }

    /// Verify and unwrap a refresh token.
    pub fn verify_refresh(&self, token_b64: &str) -> Result<RefreshPayload> {
        match self.verify(token_b64)? {
            Payload::Refresh(p) => Ok(p),
            _ => Err(Error::Token(lib_token::Error::InvalidToken(
                "expected refresh token".into(),
            ))),
        }
    }

    /// Verify and unwrap an id token.
    pub fn verify_id(&self, token_b64: &str) -> Result<IdPayload> {
        match self.verify(token_b64)? {
            Payload::Id(p) => Ok(p),
            _ => Err(Error::Token(lib_token::Error::InvalidToken(
                "expected id token".into(),
            ))),
        }
    }

    // =====================================================================
    // Internals
    // =====================================================================

    /// Sign any payload with the given key_id, return base64.
    fn sign<P>(&self, kid: lib_protocol::identifiers::KeyId, payload: P) -> Result<String>
    where
        P: lib_token::payload::PayloadTrait,
    {
        let token = self.ks.sign_token(kid, payload)?;
        Ok(token.to_base64())
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_ids_are_distinct() {
        let ids = vec![
            key_id::ACCESS.0,
            key_id::REFRESH.0,
            key_id::ID.0,
            key_id::CSRF.0,
            key_id::TMP.0,
        ];
        let ids_len = ids.len();

        let mut sorted = ids;
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids_len, "KeyIds must be unique");
    }
}
