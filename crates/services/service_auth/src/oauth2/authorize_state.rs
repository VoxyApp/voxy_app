//! `PackedAuthorizeState` — состояние OAuth2 authorize-flow.
//!
//! Живёт между запросами в URL как `packed=<base64url(encrypted)>`.
//! Stateless: никаких БД-записей. Целостность защищена:
//! - `StateCrypto` шифрует MessagePack-представление (AES-GCM / ChaCha20).
//! - `cookie_hash` связывает state с cookie `auth_secret`, которая
//!   генерируется на первом `/authorize` и живёт 10 минут.
//! - `rnd_nonce` делает каждый packed-блоб уникальным.
//!
//! Все проверки собраны в `validate`. Ожидания описаны в `expectations.rs`.

use lib_auth::{
    CodeChallenge, CodeChallengeMethod, Nonce, Prompt, RedirectUri, ResponseType, State,
};
use lib_crypto::{hash::Sha256Hash, random::TryRandom, sym::StateCrypto};
use lib_protocol::{
    PermMask,
    identifiers::{ClientId, TenantId},
};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::oauth2::StateSecret;
use crate::oauth2::expectations::AuthorizeExpectations;

// =============================================================
// AuthLevel / SecondFactor / AuthStep
// =============================================================

/// Уровень доверия текущей аутентификации.
///
/// Растёт по ходу flow: Password → Totp/WebAuthn. Живёт в `AuthStep`,
/// не в tmp-токене. tmp — только identity (кто), auth_level — состояние flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum AuthLevel {
    Anonymous = 0,
    Password = 1,
    Totp = 2,
    WebAuthn = 3,
    Access = 4,
}

impl Default for AuthLevel {
    fn default() -> Self {
        Self::Anonymous
    }
}

/// Данные текущего второго фактора.
///
/// Пока только TOTP. WebAuthn/QR добавятся сюда же, без изменения
/// общего каркаса `AuthStep`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SecondFactor {
    Totp { attempts: u8 },
    // WebAuthn { challenge: [u8; 32], credential_ids: Vec<Vec<u8>> },
    // Qr { session_id: Uuid, poll_count: u32 },
}

/// Состояние flow. Единственный носитель auth_level и factor_data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AuthStep {
    /// Только что пришли, юзер не залогинен.
    Anonymous,

    /// Залогинен паролем, ждём второй фактор.
    AwaitingSecondFactor {
        auth_level: AuthLevel,
        factor: SecondFactor,
    },

    /// Все факторы пройдены, нужно согласие.
    AwaitingConsent { auth_level: AuthLevel },

    /// Все факторы и consent пройдены, можно выдавать code.
    Ready { auth_level: AuthLevel },
}

// =============================================================
// PackedAuthorizeState
// =============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackedAuthorizeState {
    // ============ ПАРАМЕТРЫ ЗАПРОСА (от клиента) ============
    pub client_id: ClientId,
    pub redirect_uri: RedirectUri,
    pub original_state: State,
    pub requested_perms: Option<PermMask>,
    pub response_type: ResponseType,
    pub code_challenge: CodeChallenge,
    pub code_challenge_method: CodeChallengeMethod,
    pub nonce: Option<Nonce>,
    pub prompt: Prompt,

    // ============ CONSENT ============
    pub granted_perms: PermMask,
    pub is_confirmed: bool,

    // ============ TENANT ============
    pub tenant_id: TenantId,

    // ============ FLOW ============
    pub step: AuthStep,

    // ============ БЕЗОПАСНОСТЬ ============
    pub exp: i64,
    pub cookie_hash: Sha256Hash,
    pub rnd_nonce: Nonce,
}

impl PackedAuthorizeState {
    /// Единственный метод валидации.
    ///
    /// Проверяет:
    /// 1. `exp` — state не просрочен.
    /// 2. `cookie_hash == hash(secret)` — state привязан к браузеру.
    /// 3. `tenant_id == expected.tenant_id` — tenant не подменён.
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
            requested_perms: params.perms,
            response_type: params.response_type,
            code_challenge: params.code_challenge,
            code_challenge_method: params.code_challenge_method,
            nonce: params.nonce,
            prompt: params.prompt.unwrap_or_default(),

            granted_perms: PermMask::none(),
            is_confirmed: false,

            tenant_id,
            step: AuthStep::Anonymous,

            exp,
            cookie_hash: secret.hash(),
            rnd_nonce: Nonce::try_rand()?,
        })
    }

    /// Установить уровень после логина.
    ///
    /// `needs_second_factor = Some(...)` — переходим в `AwaitingSecondFactor`.
    /// `None` — сразу `AwaitingConsent` (consent либо покажется, либо
    /// `handle_continue` переведёт в `Ready`).
    pub fn set_authenticated(
        &mut self,
        auth_level: AuthLevel,
        needs_second_factor: Option<SecondFactor>,
    ) {
        self.step = match needs_second_factor {
            Some(factor) => AuthStep::AwaitingSecondFactor { auth_level, factor },
            None => AuthStep::AwaitingConsent { auth_level },
        };
    }

    /// Отметить согласие. Переводит `step` в `Ready`.
    pub fn with_consent(mut self, approved: PermMask, new_secret: &StateSecret) -> Result<Self> {
        // Если granted_perms ещё не заполнен (consent на первом шаге) —
        // берём approved напрямую. Если заполнен (например, после login) —
        // пересекаем с approved.
        let base = if self.granted_perms.is_empty() {
            approved
        } else {
            self.granted_perms
        };
        self.granted_perms = base & approved;

        self.is_confirmed = true;

        let new_step = match self.step {
            AuthStep::AwaitingConsent { auth_level } => Some(AuthStep::Ready { auth_level }),
            _ => None,
        };
        if let Some(step) = new_step {
            self.step = step;
        }

        self.rotate_secret(new_secret)?;
        Ok(self)
    }

    /// Ротация секрета: обновляет cookie_hash, rnd_nonce, exp.
    pub fn rotate_secret(&mut self, secret: &StateSecret) -> Result<()> {
        self.cookie_hash = secret.hash();
        self.rnd_nonce = Nonce::try_rand()?;
        self.exp = chrono::Utc::now().timestamp() + crate::consts::oauth2::AUTHORIZE_STATE_TTL_SEC;
        Ok(())
    }

    /// Запаковать, ротируя секрет.
    pub fn pack_with_new_secret(
        mut self,
        new_secret: &StateSecret,
        crypto: &StateCrypto,
    ) -> Result<String> {
        self.rotate_secret(new_secret)?;
        self.pack(crypto)
    }

    pub fn verify_secret(&self, secret: &StateSecret) -> bool {
        secret.hash().ct_eq(&self.cookie_hash)
    }

    pub fn is_expired(&self) -> bool {
        self.exp < chrono::Utc::now().timestamp()
    }

    pub fn pack(&self, crypto: &StateCrypto) -> Result<String> {
        crypto.pack(self).map_err(Error::Crypto)
    }

    pub fn unpack(s: &str, crypto: &StateCrypto) -> Result<Self> {
        crypto.unpack(s).map_err(Error::Crypto)
    }

    // --- Getters ---

    pub fn client_id(&self) -> ClientId {
        self.client_id
    }

    pub fn tenant_id(&self) -> TenantId {
        self.tenant_id
    }

    pub fn redirect_uri_str(&self) -> Result<&str> {
        self.redirect_uri.as_str().map_err(Error::from)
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthorizeContinueParams {
    pub packed: String,
}

// =============================================================
// Tests
// =============================================================

#[cfg(test)]
mod tests {
    use super::*;
    use lib_auth::{CodeChallengeMethod, Prompt, RedirectUri, ResponseType, State};
    use lib_crypto::sym::StateCrypto;
    use lib_protocol::identifiers::{ClientId, IdUuid, TenantId};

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
        let tenant_id = TenantId::new(7);

        let state =
            PackedAuthorizeState::new(params(client, Prompt::Submit), tenant_id, &secret).unwrap();

        let packed = state.pack(&crypto).unwrap();
        let unpacked = PackedAuthorizeState::unpack(&packed, &crypto).unwrap();

        assert_eq!(unpacked.client_id, client);
        assert_eq!(unpacked.tenant_id, tenant_id);
        assert_eq!(unpacked.prompt, Prompt::Submit);
        assert!(!unpacked.is_confirmed());
        assert!(unpacked.verify_secret(&secret));
        assert!(matches!(unpacked.step, AuthStep::Anonymous));
    }

    #[test]
    fn with_consent_sets_flag_and_rotates() {
        let secret1 = StateSecret::try_rand().unwrap();
        let secret2 = StateSecret::try_rand().unwrap();
        let client = ClientId::now_v7();

        let mut state =
            PackedAuthorizeState::new(params(client, Prompt::Submit), TenantId::new(7), &secret1)
                .unwrap();

        state.set_authenticated(AuthLevel::Password, None);
        let updated = state
            .with_consent(PermMask::from_bits(0b0011), &secret2)
            .unwrap();

        assert!(updated.is_confirmed());
        assert_eq!(updated.granted_perms.to_bits(), 0b0011);
        assert!(updated.verify_secret(&secret2));
        assert!(!updated.verify_secret(&secret1));
        assert!(matches!(updated.step, AuthStep::Ready { .. }));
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
    fn set_authenticated_moves_step() {
        let secret = StateSecret::try_rand().unwrap();
        let mut state = PackedAuthorizeState::new(
            params(ClientId::now_v7(), Prompt::Submit),
            TenantId::new(7),
            &secret,
        )
        .unwrap();

        state.set_authenticated(AuthLevel::Password, None);
        assert!(matches!(
            state.step,
            AuthStep::AwaitingConsent {
                auth_level: AuthLevel::Password
            }
        ));

        state.set_authenticated(
            AuthLevel::Password,
            Some(SecondFactor::Totp { attempts: 0 }),
        );
        assert!(matches!(state.step, AuthStep::AwaitingSecondFactor { .. }));
    }
}
