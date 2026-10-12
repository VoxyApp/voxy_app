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

use lib_protocol::{
    PermMask,
    identifiers::{ClientId, SessionId, TenantId, UserId},
};
use lib_token::{
    Attributes, Token, UserDataMask,
    keystore::KeyStore,
    payload::{AccessPayload, CsrfPayload, IdPayload, Payload, RefreshPayload, TmpPayload},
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

    pub fn generate_tmp(
        &self,
        user_id: Option<UserId>,
        client_id: ClientId,
        tenant_id: TenantId,
    ) -> Result<String> {
        let ttl = crate::consts::oauth2::TMP_TOKEN_TTL_SEC;
        let payload = TmpPayload::now(ttl, user_id, tenant_id, client_id);
        self.sign(key_id::TMP, payload)
    }

    pub fn verify_tmp(&self, token_b64: &str) -> Result<TmpPayload> {
        match self.verify(token_b64)? {
            Payload::Tmp(p) => Ok(p),
            _ => Err(Error::Token(lib_token::Error::InvalidToken(
                "expected tmp token".into(),
            ))),
        }
    }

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
        refresh_secret: SessionSecret,
    ) -> Result<String> {
        let ttl = service_config().REFRESH_TOKEN_DURATION_SEC as i64;

        let payload = RefreshPayload::new(
            ttl,
            user_id,
            session_id,
            client_id,
            tenant_id,
            refresh_secret.0,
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

#[cfg(test)]
mod tests {
    use crate::test_utils::*;
    use lib_auth::CodeChallengeMethod;
    use lib_common::runtime::tokio;
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
    };

    fn attrs_default() -> lib_token::Attributes {
        lib_token::Attributes {
            tenant_id: TenantId::new(1),
            region: Region::Russia,
            trust_level: TrustLevel::User,
            flags: Flags::EMAIL_VERIFIED,
            _reserved: 0,
        }
    }

    // =============================================================
    // key ids
    // =============================================================

    #[test]
    fn key_ids_are_distinct() {
        let ids = test_key_ids().to_vec();
        let n = ids.len();
        let mut sorted = ids;
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), n, "KeyIds must be unique");
    }

    // =============================================================
    // access
    // =============================================================

    #[tokio::test]
    async fn access_roundtrip() {
        let svc = make_token_service().await;
        let user_id = UserId::now_v7();
        let client_id = ClientId::now_v7();
        let session_id = SessionId::now_v7();

        let token = svc
            .generate_access(
                Some(user_id),
                client_id,
                session_id,
                PermMask::from_bits(0b11),
                attrs_default(),
            )
            .unwrap();

        let payload = svc.verify_access(&token).unwrap();
        assert_eq!(payload.user_id, Some(user_id));
        assert_eq!(payload.client_id, client_id);
        assert_eq!(payload.session_id, session_id);
        assert_eq!(payload.perm_mask.to_bits(), 0b11);
        assert_eq!(payload.attributes.tenant_id, TenantId::new(1));
    }

    #[tokio::test]
    async fn access_wrong_type() {
        let svc = make_token_service().await;
        let secret = make_session_secret();

        let token = svc
            .generate_refresh(
                Some(UserId::now_v7()),
                ClientId::now_v7(),
                SessionId::now_v7(),
                TenantId::new(1),
                secret,
            )
            .unwrap();

        assert!(svc.verify_access(&token).is_err());
    }

    // =============================================================
    // refresh
    // =============================================================

    #[tokio::test]
    async fn refresh_roundtrip() {
        let svc = make_token_service().await;
        let user_id = UserId::now_v7();
        let client_id = ClientId::now_v7();
        let session_id = SessionId::now_v7();
        let secret = make_session_secret();

        let token = svc
            .generate_refresh(
                Some(user_id),
                client_id,
                session_id,
                TenantId::new(1),
                secret.clone(),
            )
            .unwrap();

        let payload = svc.verify_refresh(&token).unwrap();
        assert_eq!(payload.user_id, Some(user_id));
        assert_eq!(payload.session_id, session_id);
        assert_eq!(payload.client_id, client_id);
        assert_eq!(payload.secret, secret.0);
        assert_eq!(payload.tenant_id, TenantId::new(1));
    }

    #[tokio::test]
    async fn refresh_wrong_type() {
        let svc = make_token_service().await;
        let token = svc
            .generate_access(
                Some(UserId::now_v7()),
                ClientId::now_v7(),
                SessionId::now_v7(),
                PermMask::none(),
                attrs_default(),
            )
            .unwrap();

        assert!(svc.verify_refresh(&token).is_err());
    }

    // =============================================================
    // id
    // =============================================================

    #[tokio::test]
    async fn id_roundtrip() {
        let svc = make_token_service().await;
        let user_id = UserId::now_v7();

        let token = svc
            .generate_id(
                user_id,
                ClientId::now_v7(),
                SessionId::now_v7(),
                attrs_default(),
                Some(12345),
            )
            .unwrap();

        let payload = svc.verify_id(&token).unwrap();
        assert_eq!(payload.user_id, user_id);
        assert_eq!(payload.nonce, Some(12345));
    }

    #[tokio::test]
    async fn id_wrong_type() {
        let svc = make_token_service().await;
        let token = svc
            .generate_access(
                Some(UserId::now_v7()),
                ClientId::now_v7(),
                SessionId::now_v7(),
                PermMask::none(),
                attrs_default(),
            )
            .unwrap();

        assert!(svc.verify_id(&token).is_err());
    }

    // =============================================================
    // csrf
    // =============================================================

    #[tokio::test]
    async fn csrf_no_session() {
        let svc = make_token_service().await;
        let token = svc.generate_csrf(None).unwrap();

        match svc.verify(&token).unwrap() {
            lib_token::payload::Payload::Csrf(p) => assert!(p.session_id.is_none()),
            _ => panic!("expected csrf"),
        }
    }

    #[tokio::test]
    async fn csrf_with_session() {
        let svc = make_token_service().await;
        let session_id = SessionId::now_v7();
        let token = svc.generate_csrf(Some(session_id)).unwrap();

        match svc.verify(&token).unwrap() {
            lib_token::payload::Payload::Csrf(p) => assert_eq!(p.session_id, Some(session_id)),
            _ => panic!("expected csrf"),
        }
    }

    // =============================================================
    // tampering
    // =============================================================

    #[tokio::test]
    async fn tampered_token_rejected() {
        let svc = make_token_service().await;
        let token = svc
            .generate_access(
                Some(UserId::now_v7()),
                ClientId::now_v7(),
                SessionId::now_v7(),
                PermMask::none(),
                attrs_default(),
            )
            .unwrap();

        let mut chars: Vec<char> = token.chars().collect();
        let last = chars.len() - 1;
        chars[last] = if chars[last] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();

        assert!(svc.verify_access(&tampered).is_err());
    }

    // =============================================================
    // pkce helpers (не относятся к TokenService, но используем
    // make_token_service как источник KeyStore — на будущее)
    // =============================================================

    #[test]
    fn pkce_s256_roundtrip() {
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();
        assert!(CodeChallengeMethod::S256.verify(&verifier, &challenge));
    }
}
