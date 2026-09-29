//! `PackedTokenState` — состояние между `/authorize/continue` и `/token`.
//!
//! Живёт как OAuth2 `code` в `redirect_uri?code=...`. Stateless:
//! целостность защищена шифрованием (`StateCrypto`) + одноразовым
//! `TokenSecret` в Redis по `nonce`. `nonce` лежит внутри самого
//! стейта, а `TokenSecret` — снаружи, в Redis — их связка и даёт
//! «одноразовость» кода.
//!
//! Все проверки — в `validate`. Ожидания описаны в `expectations.rs`.

use chrono::Utc;
use lib_auth::{CodeChallenge, CodeVerifier, Nonce, RedirectUri};
use lib_crypto::{hash::Sha256Hash, random::TryRandom, sym::StateCrypto};
use lib_protocol::{
    PermMask,
    identifiers::{ClientId, UserId},
};
use lib_token::Attributes;
use serde::{Deserialize, Serialize};

use crate::consts::oauth2;
use crate::error::{Error, Result};
use crate::oauth2::TokenSecret;
use crate::oauth2::expectations::TokenExpectations;

// =============================================================
// PackedTokenState
// =============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackedTokenState {
    // ============ ДАННЫЕ ДЛЯ /TOKEN ============
    pub client_id: ClientId,
    pub user_id: UserId,
    pub redirect_uri: RedirectUri,
    pub granted_perms: PermMask,
    pub code_challenge: CodeChallenge,
    pub attributes: Attributes,

    // ============ БЕЗОПАСНОСТЬ ============
    pub exp: i64,
    pub token_hash: Sha256Hash,
    pub nonce: Nonce,
}

impl PackedTokenState {
    /// Единственный метод валидации code на `/token`.
    ///
    /// Проверяет ВСЁ:
    /// 1. `exp` — code не просрочен.
    /// 2. `token_hash == hash(secret)` — code привязан к одноразовому секрету.
    /// 3. `attributes.tenant_id == expected.tenant_id` — tenant match.
    /// 4. `client_id == expected.client_id` — клиент тот же, что начал flow.
    /// 5. `SHA256(verifier) == code_challenge` — PKCE.
    ///
    /// `secret` достаётся из Redis снаружи (I/O, не место для чистой
    /// структуры). Все остальные проверки — здесь.
    pub fn validate(&self, secret: &TokenSecret, expected: TokenExpectations<'_>) -> Result<()> {
        if self.is_expired() {
            return Err(Error::Auth(
                lib_auth::errors::TokenError::StateExpired.into(),
            ));
        }

        if !self.verify_secret(secret) {
            return Err(Error::Auth(
                lib_auth::errors::FormatError::InvalidTokenSecret.into(),
            ));
        }

        if self.attributes.tenant_id != expected.tenant_id {
            tracing::warn!(
                expected_tenant = %expected.tenant_id,
                state_tenant = %self.attributes.tenant_id,
                "token state tenant mismatch",
            );
            return Err(Error::Auth(
                lib_auth::errors::MatchingError::TenantIdNotMatching.into(),
            ));
        }

        if self.client_id != expected.client_id {
            tracing::warn!(
                expected_client = %expected.client_id,
                state_client = %self.client_id,
                "token state client mismatch",
            );
            return Err(Error::Auth(
                lib_auth::errors::MatchingError::ClientIdNotMatching.into(),
            ));
        }

        if !self.verify_code_verifier(expected.code_verifier) {
            return Err(Error::Auth(
                lib_auth::errors::TokenError::InvalidVerifier.into(),
            ));
        }

        Ok(())
    }
}

impl PackedTokenState {
    /// Создать state. `exp = now + CODE_TTL_SEC`.
    pub fn new(
        client_id: ClientId,
        user_id: UserId,
        redirect_uri: RedirectUri,
        granted_perms: PermMask,
        code_challenge: CodeChallenge,
        attributes: Attributes,
        secret: &TokenSecret,
    ) -> Result<Self> {
        Ok(Self {
            client_id,
            user_id,
            redirect_uri,
            granted_perms,
            code_challenge,
            attributes,
            exp: Utc::now().timestamp() + oauth2::CODE_TTL_SEC as i64,
            token_hash: secret.hash(),
            nonce: Nonce::try_rand()?,
        })
    }

    /// Проверить PKCE: `SHA256(verifier) == code_challenge`.
    pub fn verify_code_verifier(&self, verifier: &CodeVerifier) -> bool {
        verifier
            .to_challenge()
            .constant_time_eq(&self.code_challenge)
    }

    pub fn verify_secret(&self, secret: &TokenSecret) -> bool {
        self.token_hash.ct_eq(&secret.hash()).into()
    }

    pub fn is_expired(&self) -> bool {
        self.exp < Utc::now().timestamp()
    }

    pub fn pack(&self, crypto: &StateCrypto) -> Result<String> {
        crypto.pack(self).map_err(Error::Crypto)
    }

    pub fn unpack(s: &str, crypto: &StateCrypto) -> Result<Self> {
        crypto.unpack(s).map_err(Error::Crypto)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_auth::CodeChallengeMethod;
    use lib_crypto::random::TryRandom;
    use lib_crypto::sym::StateCrypto;
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{ClientId, IdUuid, TenantId, UserId},
    };

    fn attrs(tenant: TenantId) -> Attributes {
        Attributes {
            tenant_id: tenant,
            region: Region::Russia,
            trust_level: TrustLevel::User,
            flags: Flags::EMAIL_VERIFIED,
            _reserved: 0,
        }
    }

    fn code_challenge() -> CodeChallenge {
        CodeChallenge::from_sha256(Sha256Hash::try_rand().unwrap())
    }

    fn sample_state(
        client_id: ClientId,
        tenant: TenantId,
        secret: &TokenSecret,
    ) -> PackedTokenState {
        PackedTokenState::new(
            client_id,
            UserId::now_v7(),
            RedirectUri::from_str("https://example.com/cb"),
            PermMask::from_bits(0b1011),
            code_challenge(),
            attrs(tenant),
            secret,
        )
        .unwrap()
    }

    #[test]
    fn pack_unpack_roundtrip() {
        let crypto = StateCrypto::random();
        let secret = TokenSecret::try_rand().unwrap();
        let client_id = ClientId::now_v7();
        let tenant = TenantId::new(7);

        let state = sample_state(client_id, tenant, &secret);

        let packed = state.pack(&crypto).unwrap();
        let unpacked = PackedTokenState::unpack(&packed, &crypto).unwrap();

        assert_eq!(unpacked.client_id, client_id);
        assert_eq!(unpacked.granted_perms.to_bits(), 0b1011);
        assert_eq!(unpacked.attributes.tenant_id, tenant);
        assert!(unpacked.verify_secret(&secret));
    }

    #[test]
    fn validate_ok() {
        let secret = TokenSecret::try_rand().unwrap();
        let tenant = TenantId::new(7);
        let client_id = ClientId::now_v7();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client_id,
            UserId::now_v7(),
            RedirectUri::from_str("https://example.com/cb"),
            PermMask::none(),
            challenge,
            attrs(tenant),
            &secret,
        )
        .unwrap();

        state
            .validate(
                &secret,
                TokenExpectations {
                    tenant_id: tenant,
                    client_id,
                    code_verifier: &verifier,
                },
            )
            .unwrap();
    }

    #[test]
    fn validate_rejects_wrong_secret() {
        let secret1 = TokenSecret::try_rand().unwrap();
        let secret2 = TokenSecret::try_rand().unwrap();
        let tenant = TenantId::new(7);
        let client_id = ClientId::now_v7();
        let (verifier, _) = CodeChallengeMethod::S256.generate().unwrap();

        let state = sample_state(client_id, tenant, &secret1);

        let err = state
            .validate(
                &secret2,
                TokenExpectations {
                    tenant_id: tenant,
                    client_id,
                    code_verifier: &verifier,
                },
            )
            .unwrap_err();
        assert!(matches!(
            err,
            Error::Auth(lib_auth::Error::Format(
                lib_auth::errors::FormatError::InvalidTokenSecret
            ))
        ));
    }

    #[test]
    fn validate_rejects_expired() {
        let secret = TokenSecret::try_rand().unwrap();
        let tenant = TenantId::new(7);
        let client_id = ClientId::now_v7();
        let (verifier, _) = CodeChallengeMethod::S256.generate().unwrap();

        let mut state = sample_state(client_id, tenant, &secret);
        state.exp = Utc::now().timestamp() - 1;

        let err = state
            .validate(
                &secret,
                TokenExpectations {
                    tenant_id: tenant,
                    client_id,
                    code_verifier: &verifier,
                },
            )
            .unwrap_err();
        assert!(matches!(
            err,
            Error::Auth(lib_auth::Error::Token(
                lib_auth::errors::TokenError::StateExpired
            ))
        ));
    }

    #[test]
    fn validate_rejects_wrong_tenant() {
        let secret = TokenSecret::try_rand().unwrap();
        let client_id = ClientId::now_v7();
        let (verifier, _) = CodeChallengeMethod::S256.generate().unwrap();

        let state = sample_state(client_id, TenantId::new(7), &secret);

        let err = state
            .validate(
                &secret,
                TokenExpectations {
                    tenant_id: TenantId::new(8),
                    client_id,
                    code_verifier: &verifier,
                },
            )
            .unwrap_err();
        assert!(matches!(
            err,
            Error::Auth(lib_auth::Error::Matching(
                lib_auth::errors::MatchingError::TenantIdNotMatching
            ))
        ));
    }

    #[test]
    fn validate_rejects_wrong_client() {
        let secret = TokenSecret::try_rand().unwrap();
        let tenant = TenantId::new(7);
        let (verifier, _) = CodeChallengeMethod::S256.generate().unwrap();

        let state = sample_state(ClientId::now_v7(), tenant, &secret);

        let err = state
            .validate(
                &secret,
                TokenExpectations {
                    tenant_id: tenant,
                    client_id: ClientId::now_v7(),
                    code_verifier: &verifier,
                },
            )
            .unwrap_err();
        assert!(matches!(
            err,
            Error::Auth(lib_auth::Error::Matching(
                lib_auth::errors::MatchingError::ClientIdNotMatching
            ))
        ));
    }

    #[test]
    fn validate_rejects_bad_pkce() {
        let secret = TokenSecret::try_rand().unwrap();
        let tenant = TenantId::new(7);
        let client_id = ClientId::now_v7();
        let (_, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            client_id,
            UserId::now_v7(),
            RedirectUri::from_str("https://example.com/cb"),
            PermMask::none(),
            challenge,
            attrs(tenant),
            &secret,
        )
        .unwrap();

        let wrong = CodeVerifier::try_rand().unwrap();

        let err = state
            .validate(
                &secret,
                TokenExpectations {
                    tenant_id: tenant,
                    client_id,
                    code_verifier: &wrong,
                },
            )
            .unwrap_err();
        assert!(matches!(
            err,
            Error::Auth(lib_auth::Error::Token(
                lib_auth::errors::TokenError::InvalidVerifier
            ))
        ));
    }

    #[test]
    fn pkce_present_checks_hash() {
        let secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            ClientId::now_v7(),
            UserId::now_v7(),
            RedirectUri::from_str("https://example.com/cb"),
            PermMask::none(),
            challenge,
            attrs(TenantId::new(7)),
            &secret,
        )
        .unwrap();

        assert!(state.verify_code_verifier(&verifier));
        let wrong = CodeVerifier::try_rand().unwrap();
        assert!(!state.verify_code_verifier(&wrong));
    }
}
