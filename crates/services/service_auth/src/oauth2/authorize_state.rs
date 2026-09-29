//! `PackedAuthorizeState` — состояние OAuth2 authorize-flow.
//!
//! Живёт между запросами в URL как `packed=<base64url(encrypted)>`.
//! Stateless: никаких БД-записей. Целостность защищена:
//! - `StateCrypto` шифрует MessagePack-представление (AES-GCM / ChaCha20).
//! - `cookie_hash` связывает state с cookie `auth_secret`, которая
//!   генерируется на первом `/authorize` и живёт 10 минут.
//! - `rnd_nonce` делает каждый packed-блоб уникальным.
//!
//! Все проверки собраны в `validate` / `validate_with_user` /
//! `validate_creation`. Ожидания описаны в `expectations.rs`.

use lib_auth::{
    CodeChallenge, CodeChallengeMethod, Nonce, Prompt, RedirectUri, ResponseType, State,
};
use lib_crypto::{hash::Sha256Hash, random::TryRandom, sym::StateCrypto};
use lib_protocol::{
    PermMask,
    identifiers::{ClientId, TenantId, UserId},
};
use lib_token::Attributes;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::oauth2::StateSecret;
use crate::oauth2::expectations::{
    AuthorizeExpectations, AuthorizeRequestExpectations, AuthorizeUserExpectations,
};

// =============================================================
// PackedAuthorizeState
// =============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackedAuthorizeState {
    // ============ ПАРАМЕТРЫ ЗАПРОСА (от клиента) ============
    pub client_id: ClientId,
    pub redirect_uri: RedirectUri,
    pub original_state: State,
    pub perms: Option<PermMask>,
    pub response_type: ResponseType,
    pub code_challenge: CodeChallenge,
    pub code_challenge_method: CodeChallengeMethod,
    pub nonce: Option<Nonce>,
    pub prompt: Prompt,

    // ============ ДАННЫЕ ПОЛЬЗОВАТЕЛЯ ============
    pub user_id: Option<UserId>,
    pub granted_perms: PermMask,
    pub attributes: Attributes,
    pub is_confirmed: bool,

    // ============ БЕЗОПАСНОСТЬ ============
    pub exp: i64,
    pub cookie_hash: Sha256Hash,
    pub rnd_nonce: Nonce,
}

impl PackedAuthorizeState {
    /// Единственный метод валидации для случая «user ещё не известен».
    ///
    /// Проверяет:
    /// 1. `exp` — state не просрочен.
    /// 2. `cookie_hash == hash(secret)` — state привязан к браузеру.
    /// 3. `attributes.tenant_id == expected.tenant_id` — tenant не подменён.
    pub fn validate(&self, expected: AuthorizeExpectations<'_>) -> Result<()> {
        if self.is_expired() {
            return Err(Error::Auth(
                lib_auth::errors::AuthorizeError::StateExpired.into(),
            ));
        }

        if !self.verify_secret(expected.secret) {
            return Err(Error::Auth(
                lib_auth::errors::FormatError::InvalidAuthSecret.into(),
            ));
        }

        if self.tenant_id() != expected.tenant_id {
            tracing::warn!(
                expected_tenant = %expected.tenant_id,
                state_tenant = %self.tenant_id(),
                "authorize state tenant mismatch",
            );
            return Err(Error::Auth(
                lib_auth::errors::MatchingError::TenantIdNotMatching.into(),
            ));
        }

        Ok(())
    }

    /// Валидация с привязкой к конкретному user.
    ///
    /// Дополнительно сверяет `self.user_id == Some(expected.user_id)`.
    /// Это защита от подмены state между шагами flow: если state
    /// сгенерирован для user A, а на /authorize/continue пришёл
    /// запрос от user B — получим ошибку.
    pub fn validate_with_user(&self, expected: AuthorizeUserExpectations<'_>) -> Result<()> {
        self.validate(AuthorizeExpectations {
            tenant_id: expected.tenant_id,
            secret: expected.secret,
        })?;

        match self.user_id {
            Some(state_user) if state_user == expected.user_id => Ok(()),
            Some(state_user) => {
                tracing::warn!(
                    expected_user = %expected.user_id,
                    state_user = %state_user,
                    "authorize state user mismatch",
                );
                Err(Error::Auth(
                    lib_auth::errors::MatchingError::UserIdNotMatching.into(),
                ))
            }
            None => {
                tracing::warn!("authorize state has no user_id, but validate_with_user was called");
                Err(Error::Auth(
                    lib_auth::errors::AuthorizeError::LoginRequired.into(),
                ))
            }
        }
    }
}

impl PackedAuthorizeState {
    /// Создать новое состояние на `/authorize`.
    pub fn new(
        params: AuthorizeFirstParams,
        tenant_id: TenantId,
        secret: &StateSecret,
    ) -> Result<Self> {
        let exp = chrono::Utc::now().timestamp() + crate::consts::oauth2::AUTHORIZE_STATE_TTL_SEC;

        Ok(Self {
            client_id: params.client_id,
            redirect_uri: params.redirect_uri,
            original_state: params.state,
            perms: params.perms,
            response_type: params.response_type,
            code_challenge: params.code_challenge,
            code_challenge_method: params.code_challenge_method,
            nonce: params.nonce,
            prompt: params.prompt.unwrap_or_default(),

            user_id: None,
            granted_perms: PermMask::none(),
            attributes: Attributes::new(tenant_id),
            is_confirmed: false,

            exp,
            cookie_hash: secret.hash(),
            rnd_nonce: Nonce::try_rand()?,
        })
    }

    /// Обновляет `user_id`, `attributes`, `granted_perms`.
    /// Ротирует `cookie_hash`, `rnd_nonce`, `exp` через `rotate_secret`.
    pub fn with_user(
        mut self,
        user_id: UserId,
        user_perms: PermMask,
        attrs: Attributes,
        new_secret: &StateSecret,
    ) -> Result<Self> {
        self.user_id = Some(user_id);
        self.attributes = attrs;

        self.granted_perms = match self.perms {
            Some(requested) => requested & user_perms,
            None => user_perms,
        };

        self.rotate_secret(new_secret)?;

        Ok(self)
    }

    /// Отмечает согласие пользователя.
    pub fn with_consent(mut self, approved: PermMask, new_secret: &StateSecret) -> Result<Self> {
        self.granted_perms = self.granted_perms & approved;
        self.is_confirmed = true;
        self.rotate_secret(new_secret)?;
        Ok(self)
    }

    /// Ротация секрета: обновляет cookie_hash, rnd_nonce, exp.
    fn rotate_secret(&mut self, secret: &StateSecret) -> Result<()> {
        self.cookie_hash = secret.hash();
        self.rnd_nonce = Nonce::try_rand()?;
        self.exp = chrono::Utc::now().timestamp() + crate::consts::oauth2::AUTHORIZE_STATE_TTL_SEC;
        Ok(())
    }

    pub fn verify_secret(&self, secret: &StateSecret) -> bool {
        secret.hash().ct_eq(&self.cookie_hash)
    }

    pub fn is_expired(&self) -> bool {
        self.exp < chrono::Utc::now().timestamp()
    }

    /// Упаковать в строку. Шифруется через `StateCrypto`.
    pub fn pack(&self, crypto: &StateCrypto) -> Result<String> {
        crypto.pack(self).map_err(Error::Crypto)
    }

    /// Распаковать из строки.
    pub fn unpack(s: &str, crypto: &StateCrypto) -> Result<Self> {
        crypto.unpack(s).map_err(Error::Crypto)
    }

    // --- Getters ---

    pub fn client_id(&self) -> ClientId {
        self.client_id
    }

    pub fn tenant_id(&self) -> TenantId {
        self.attributes.tenant_id
    }

    pub fn redirect_uri_bytes(&self) -> &[u8] {
        self.redirect_uri.as_bytes()
    }

    pub fn redirect_uri_str(&self) -> Result<&str> {
        self.redirect_uri.as_str().map_err(Error::from)
    }

    pub fn user_id(&self) -> Option<UserId> {
        self.user_id
    }

    pub fn original_state(&self) -> State {
        self.original_state.clone()
    }

    pub fn is_confirmed(&self) -> bool {
        self.is_confirmed
    }
}

// =============================================================
// Входные параметры
// =============================================================

/// `GET /authorize` — первичный запрос. Все параметры обязательны,
/// валидируются на этапе HTTP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthorizeFirstParams {
    pub client_id: ClientId,
    pub response_type: ResponseType,
    pub redirect_uri: RedirectUri,
    pub state: State,
    pub prompt: Option<Prompt>,
    pub perms: Option<PermMask>,
    pub nonce: Option<Nonce>,
    pub code_challenge: CodeChallenge,
    pub code_challenge_method: CodeChallengeMethod,
}

/// `GET /authorize/continue` — возврат после логина.
/// Содержит только `packed` state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthorizeContinueParams {
    pub packed: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_auth::{CodeChallengeMethod, Prompt, RedirectUri, ResponseType, State};
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{ClientId, IdUuid, TenantId, UserId},
    };

    fn attrs() -> Attributes {
        Attributes {
            tenant_id: TenantId::new(7),
            region: Region::Europe,
            trust_level: TrustLevel::User,
            flags: Flags(0),
            _reserved: 0,
        }
    }

    fn params(client: ClientId, prompt: Prompt) -> AuthorizeFirstParams {
        let (_, challenge) = CodeChallengeMethod::S256.generate().unwrap();
        AuthorizeFirstParams {
            client_id: client,
            response_type: ResponseType::Code,
            redirect_uri: RedirectUri::from_str("https://example.com/cb"),
            state: State::try_rand().unwrap(),
            prompt: Some(prompt),
            perms: None,
            nonce: None,
            code_challenge: challenge,
            code_challenge_method: CodeChallengeMethod::S256,
        }
    }

    #[test]
    fn pack_unpack_roundtrip() {
        let crypto = StateCrypto::random();
        let secret = StateSecret::try_rand().unwrap();
        let client = ClientId::now_v7();

        let state =
            PackedAuthorizeState::new(params(client, Prompt::Submit), TenantId::new(7), &secret)
                .unwrap();

        let packed = state.pack(&crypto).unwrap();
        let unpacked = PackedAuthorizeState::unpack(&packed, &crypto).unwrap();

        assert_eq!(unpacked.client_id, client);
        assert_eq!(unpacked.prompt, Prompt::Submit);
        assert!(unpacked.user_id.is_none());
        assert!(!unpacked.is_confirmed());
        assert!(unpacked.verify_secret(&secret));
    }

    #[test]
    fn with_user_sets_fields_and_rotates_secret() {
        let secret1 = StateSecret::try_rand().unwrap();
        let secret2 = StateSecret::try_rand().unwrap();
        let client = ClientId::now_v7();
        let user_id = UserId::now_v7();

        let state =
            PackedAuthorizeState::new(params(client, Prompt::Submit), TenantId::new(7), &secret1)
                .unwrap();

        let original_hash = state.cookie_hash;
        let original_nonce = state.rnd_nonce.clone();

        let updated = state
            .with_user(user_id, PermMask::from_bits(0b0011), attrs(), &secret2)
            .unwrap();

        assert_eq!(updated.user_id, Some(user_id));
        assert_eq!(updated.granted_perms.to_bits(), 0b0011);
        assert_ne!(updated.cookie_hash.as_bytes(), original_hash.as_bytes());
        assert_ne!(updated.rnd_nonce.as_bytes(), original_nonce.as_bytes());
        assert!(updated.verify_secret(&secret2));
        assert!(!updated.verify_secret(&secret1));
    }

    #[test]
    fn with_user_intersects_requested_perms() {
        let secret = StateSecret::try_rand().unwrap();
        let client = ClientId::now_v7();
        let user_id = UserId::now_v7();

        let mut p = params(client, Prompt::Submit);
        p.perms = Some(PermMask::from_bits(0b1111));

        let state = PackedAuthorizeState::new(p, TenantId::new(7), &secret).unwrap();
        let updated = state
            .with_user(user_id, PermMask::from_bits(0b0011), attrs(), &secret)
            .unwrap();

        assert_eq!(updated.granted_perms.to_bits(), 0b0011);
    }

    #[test]
    fn with_consent_sets_flag_and_rotates() {
        let secret1 = StateSecret::try_rand().unwrap();
        let secret2 = StateSecret::try_rand().unwrap();
        let client = ClientId::now_v7();
        let user_id = UserId::now_v7();

        let state =
            PackedAuthorizeState::new(params(client, Prompt::Submit), TenantId::new(7), &secret1)
                .unwrap()
                .with_user(user_id, PermMask::from_bits(0b1111), attrs(), &secret1)
                .unwrap();

        let updated = state
            .with_consent(PermMask::from_bits(0b0011), &secret2)
            .unwrap();

        assert!(updated.is_confirmed());
        assert_eq!(updated.granted_perms.to_bits(), 0b0011);
        assert!(updated.verify_secret(&secret2));
        assert!(!updated.verify_secret(&secret1));
    }

    #[test]
    fn validate_rejects_expired() {
        let secret = StateSecret::try_rand().unwrap();
        let mut state = PackedAuthorizeState::new(
            params(ClientId::now_v7(), Prompt::Submit),
            TenantId::new(7),
            &secret,
        )
        .unwrap();
        state.exp = chrono::Utc::now().timestamp() - 1;

        let err = state
            .validate(AuthorizeExpectations {
                tenant_id: TenantId::new(7),
                secret: &secret,
            })
            .unwrap_err();
        assert!(matches!(
            err,
            Error::Auth(lib_auth::Error::Authorize(
                lib_auth::errors::AuthorizeError::StateExpired
            ))
        ));
    }

    #[test]
    fn validate_rejects_wrong_secret() {
        let secret1 = StateSecret::try_rand().unwrap();
        let secret2 = StateSecret::try_rand().unwrap();
        let state = PackedAuthorizeState::new(
            params(ClientId::now_v7(), Prompt::Submit),
            TenantId::new(7),
            &secret1,
        )
        .unwrap();

        assert!(
            state
                .validate(AuthorizeExpectations {
                    tenant_id: TenantId::new(7),
                    secret: &secret1,
                })
                .is_ok()
        );
        assert!(
            state
                .validate(AuthorizeExpectations {
                    tenant_id: TenantId::new(7),
                    secret: &secret2,
                })
                .is_err()
        );
    }

    #[test]
    fn validate_rejects_wrong_tenant() {
        let secret = StateSecret::try_rand().unwrap();
        let state = PackedAuthorizeState::new(
            params(ClientId::now_v7(), Prompt::Submit),
            TenantId::new(7),
            &secret,
        )
        .unwrap();

        // state записан с tenant_id = 7 (из attrs()), проверим с tenant_id = 8
        let err = state
            .validate(AuthorizeExpectations {
                tenant_id: TenantId::new(8),
                secret: &secret,
            })
            .unwrap_err();
        assert!(matches!(
            err,
            Error::Auth(lib_auth::Error::Matching(
                lib_auth::errors::MatchingError::TenantIdNotMatching
            ))
        ));
    }

    #[test]
    fn validate_with_user_rejects_mismatch() {
        let secret = StateSecret::try_rand().unwrap();
        let user_a = UserId::now_v7();
        let user_b = UserId::now_v7();

        let state = PackedAuthorizeState::new(
            params(ClientId::now_v7(), Prompt::Submit),
            TenantId::new(7),
            &secret,
        )
        .unwrap()
        .with_user(user_a, PermMask::none(), attrs(), &secret)
        .unwrap();

        assert!(
            state
                .validate_with_user(AuthorizeUserExpectations {
                    tenant_id: TenantId::new(7),
                    secret: &secret,
                    user_id: user_a,
                })
                .is_ok()
        );

        assert!(
            state
                .validate_with_user(AuthorizeUserExpectations {
                    tenant_id: TenantId::new(7),
                    secret: &secret,
                    user_id: user_b,
                })
                .is_err()
        );
    }

    #[test]
    fn validate_with_user_rejects_no_user() {
        let secret = StateSecret::try_rand().unwrap();
        let state = PackedAuthorizeState::new(
            params(ClientId::now_v7(), Prompt::Submit),
            TenantId::new(7),
            &secret,
        )
        .unwrap();

        let err = state
            .validate_with_user(AuthorizeUserExpectations {
                tenant_id: TenantId::new(7),
                secret: &secret,
                user_id: UserId::now_v7(),
            })
            .unwrap_err();

        assert!(matches!(
            err,
            Error::Auth(lib_auth::Error::Authorize(
                lib_auth::errors::AuthorizeError::LoginRequired
            ))
        ));
    }
}
