//! `PackedTokenState` — состояние между `/authorize/continue` и `/token`.
//!
//! Живёт как OAuth2 `code` в `redirect_uri?code=...`. Stateless:
//! целостность защищена шифрованием (`StateCrypto`) + одноразовым
//! `TokenSecret` в Redis по `nonce`. `nonce` лежит внутри самого
//! стейта, а `TokenSecret` — снаружи, в Redis — их связка и даёт
//! «одноразовость» кода.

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
    /// Создать state. `exp = now + CODE_TTL_SEC`.
    pub fn new(
        client_id: ClientId,
        user_id: UserId,
        redirect_uri: RedirectUri,
        granted_perms: PermMask,
        code_challenge: Option<CodeChallenge>,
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

    /// Проверить срок + hash секрета.
    pub fn check(&self, secret: &TokenSecret) -> Result<()> {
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
        Ok(())
    }

    /// Проверить PKCE: `SHA256(verifier) == code_challenge`.
    /// Если `code_challenge` не задан — PKCE не требовался.
    pub fn verify_code_verifier(&self, verifier: &CodeVerifier) -> bool {
        match &self.code_challenge {
            Some(challenge) => verifier.to_challenge().constant_time_eq(challenge).into(),
            None => true,
        }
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
    use lib_crypto::random::TryRandom;
    use lib_crypto::sym::StateCrypto;
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{ClientId, IdUuid, TenantId, UserId},
    };

    fn attrs() -> Attributes {
        Attributes {
            tenant_id: TenantId::new(7),
            region: Region::Russia,
            trust_level: TrustLevel::User,
            flags: Flags::EMAIL_VERIFIED,
            _reserved: 0,
        }
    }

    #[test]
    fn pack_unpack_roundtrip() {
        let crypto = StateCrypto::random();
        let secret = TokenSecret::try_rand().unwrap();
        let client_id = ClientId::now_v7();
        let user_id = UserId::now_v7();

        let state = PackedTokenState::new(
            client_id,
            user_id,
            RedirectUri::from_str("https://example.com/cb"),
            PermMask::from_bits(0b1011),
            None,
            attrs(),
            &secret,
        )
        .unwrap();

        let packed = state.pack(&crypto).unwrap();
        let unpacked = PackedTokenState::unpack(&packed, &crypto).unwrap();

        assert_eq!(unpacked.client_id, client_id);
        assert_eq!(unpacked.user_id, user_id);
        assert_eq!(unpacked.granted_perms.to_bits(), 0b1011);
        assert_eq!(unpacked.attributes.tenant_id, TenantId::new(7));
        assert!(unpacked.verify_secret(&secret));
    }

    #[test]
    fn check_rejects_wrong_secret() {
        let secret1 = TokenSecret::try_rand().unwrap();
        let secret2 = TokenSecret::try_rand().unwrap();

        let state = PackedTokenState::new(
            ClientId::now_v7(),
            UserId::now_v7(),
            RedirectUri::from_str("https://example.com/cb"),
            PermMask::none(),
            None,
            attrs(),
            &secret1,
        )
        .unwrap();

        assert!(state.check(&secret1).is_ok());
        assert!(state.check(&secret2).is_err());
    }

    #[test]
    fn check_rejects_expired() {
        let secret = TokenSecret::try_rand().unwrap();
        let mut state = PackedTokenState::new(
            ClientId::now_v7(),
            UserId::now_v7(),
            RedirectUri::from_str("https://example.com/cb"),
            PermMask::none(),
            None,
            attrs(),
            &secret,
        )
        .unwrap();

        state.exp = Utc::now().timestamp() - 1;
        assert!(state.check(&secret).is_err());
    }

    #[test]
    fn pkce_absent_is_ok() {
        let secret = TokenSecret::try_rand().unwrap();
        let state = PackedTokenState::new(
            ClientId::now_v7(),
            UserId::now_v7(),
            RedirectUri::from_str("https://example.com/cb"),
            PermMask::none(),
            None,
            attrs(),
            &secret,
        )
        .unwrap();

        let verifier = CodeVerifier::try_rand().unwrap();
        assert!(state.verify_code_verifier(&verifier));
    }

    #[test]
    fn pkce_present_checks_hash() {
        use lib_auth::CodeChallengeMethod;

        let secret = TokenSecret::try_rand().unwrap();
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        let state = PackedTokenState::new(
            ClientId::now_v7(),
            UserId::now_v7(),
            RedirectUri::from_str("https://example.com/cb"),
            PermMask::none(),
            Some(challenge),
            attrs(),
            &secret,
        )
        .unwrap();

        assert!(state.verify_code_verifier(&verifier));

        let wrong = CodeVerifier::try_rand().unwrap();
        assert!(!state.verify_code_verifier(&wrong));
    }
}
