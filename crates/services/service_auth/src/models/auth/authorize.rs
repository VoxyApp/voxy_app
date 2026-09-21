use crate::crypt::crypto;
use chrono::Utc;
use grapple_utils::b64u;
use lib_web::auth::Prompt;
use lib_web::oauth2::validate;
use lib_web::protocol::rand::{self, Rng};
use lib_web::{
    auth::{
        errors::{AuthorizeError, FormatError, MatchingError},
        token::Attributes,
        CodeChallenge, CodeChallengeMethod, Nonce, RedirectUri, ResponseType, State,
    },
    protocol::{
        identifiers::{ClientId, TenantId, UserId},
        Lang, PermMask, Random, Sha256Hash,
    },
    Error, Result,
};
use serde::{Deserialize, Serialize};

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
    pub is_confirmed: bool,
    pub lang: Lang,

    // ============ ДАННЫЕ ПОЛЬЗОВАТЕЛЯ ============
    pub user_id: Option<UserId>,
    pub granted_perms: PermMask,
    pub attributes: Attributes,

    // ============ БЕЗОПАСНОСТЬ ============
    pub exp: i64,
    pub cookie_hash: Sha256Hash,
    pub rnd_nonce: Nonce,
}

impl PackedAuthorizeState {
    pub fn new(
        params: AuthorizeFirstParams,
        secret: &StateSecret,
        attributes: Attributes,
    ) -> Result<Self> {
        Ok(Self {
            client_id: params.client_id,
            redirect_uri: params.redirect_uri,
            original_state: params.state,
            perms: params.perms,
            response_type: params.response_type,
            code_challenge: params.code_challenge,
            code_challenge_method: params.code_challenge_method,
            nonce: params.nonce,
            lang: params.lang.unwrap_or_default(),
            is_confirmed: false,
            user_id: None,
            granted_perms: PermMask::none(),
            exp: Utc::now().timestamp() + 300,
            cookie_hash: secret.hash(),
            rnd_nonce: Nonce::rand(),
            attributes,
        })
    }

    pub fn check(&self, secret: &StateSecret) -> Result<()> {
        if self.is_expired() {
            return Err(Error::OAuth2(AuthorizeError::StateExpired.into()));
        }
        if !self.verify_secret(secret) {
            return Err(Error::OAuth2(FormatError::InvalidAuthSecret.into()));
        }
        Ok(())
    }

    pub fn check_with_user(&self, secret: &StateSecret, expected_user_id: UserId) -> Result<()> {
        self.check(secret)?;
        if self.user_id() != Some(expected_user_id) {
            return Err(Error::OAuth2(MatchingError::UserIdNotMatching.into()));
        }
        Ok(())
    }

    pub fn with_user(
        mut self,
        user_id: UserId,
        user_perms: PermMask,
        attributes: Attributes,
    ) -> Self {
        self.user_id = Some(user_id);
        self.attributes = attributes;

        match self.perms {
            Some(perms) => self.granted_perms = perms & user_perms,
            None => self.granted_perms = user_perms,
        }
        self
    }

    pub fn with_consent(mut self, approved_perms: PermMask) -> Self {
        self.granted_perms = approved_perms & self.granted_perms;
        self.is_confirmed = true;
        self
    }

    pub fn pack(&self) -> Result<String> {
        crypto().pack(self)
    }

    pub fn unpack(s: &str) -> Result<Self> {
        crypto().unpack(s)
    }

    pub fn verify_secret(&self, secret: &StateSecret) -> bool {
        secret.hash().ct_eq(&self.cookie_hash)
    }

    pub fn is_expired(&self) -> bool {
        self.exp < Utc::now().timestamp()
    }

    // Getters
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
        self.original_state
    }
    pub fn is_confirmed(&self) -> bool {
        self.is_confirmed
    }
}

#[derive(Debug, Clone, Copy)]
pub struct StateSecret([u8; 32]);

impl StateSecret {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut bytes);
        Self(bytes)
    }

    pub fn hash(&self) -> Sha256Hash {
        Sha256Hash::from_secret(&self.0)
    }

    pub fn to_base64(&self) -> String {
        b64u::encode(self.0)
    }

    pub fn from_base64(s: &str) -> Result<Self> {
        let bytes =
            b64u::decode(s).map_err(|_| Error::OAuth2(FormatError::InvalidSecret.into()))?;

        if bytes.len() != 32 {
            return Err(Error::OAuth2(FormatError::InvalidSecretLength.into()));
        }
        let mut secret = [0u8; 32];
        secret.copy_from_slice(&bytes);
        Ok(Self(secret))
    }
}

/// First authorize request - all parameters required
#[derive(Debug, Deserialize, Serialize)]
pub struct AuthorizeFirstParams {
    pub client_id: ClientId,
    pub response_type: ResponseType,
    pub redirect_uri: RedirectUri,
    pub state: State,
    pub lang: Option<Lang>,
    pub prompt: Option<Prompt>,
    pub perms: Option<PermMask>,
    pub nonce: Option<Nonce>,
    pub code_challenge: CodeChallenge,
    pub code_challenge_method: CodeChallengeMethod,
}

impl validator::Validate for AuthorizeFirstParams {
    fn validate(&self) -> std::result::Result<(), validator::ValidationErrors> {
        let mut errors = validator::ValidationErrors::new();

        // Конвертим Bytes в &str для валидации
        match self.redirect_uri.as_str() {
            Ok(uri_str) => {
                validate::redirect_uri(&mut errors, uri_str);
            }
            Err(_) => {
                let mut err = validator::ValidationError::new("invalid_utf8");
                err.message = Some("redirect_uri contains invalid UTF-8".into());
                errors.add("redirect_uri", err);
            }
        }

        if self.response_type.needs_nonce() && self.nonce.is_none() {
            let mut err = validator::ValidationError::new("required");
            err.message = Some("nonce is required for id_token or token_id response_type".into());
            errors.add("nonce", err);
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Continue authorize request - only packed state
#[derive(Debug, Deserialize, Serialize)]
pub struct AuthorizeContinueParams {
    pub packed: String,
}

impl validator::Validate for AuthorizeContinueParams {
    fn validate(&self) -> std::result::Result<(), validator::ValidationErrors> {
        // Просто проверяем что packed не пустой
        if self.packed.is_empty() {
            let mut errors = validator::ValidationErrors::new();
            let mut err = validator::ValidationError::new("required");
            err.message = Some("packed state is required".into());
            errors.add("packed", err);
            return Err(errors);
        }
        Ok(())
    }
}
