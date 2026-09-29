//! Тесты `OAuth2Service`. Разбиты по операциям.
//!
//! Всё, что нужно для сборки state'ов и сервисов, лежит здесь,
//! в `use super::super::*` + `crate::test_utils::*`.
//!
//! Каждый подмодуль — отдельный файл, чтобы diff'ы не разрастались.

#![cfg(test)]

use crate::services::oauth2_service::OidcErrorRedirect;
use lib_auth::{
    ClientSecret, CodeChallengeMethod, CodeVerifier, Prompt, RedirectUri,
    errors::{AuthorizeError, MatchingError, SessionError, TokenError},
    token::TokenResponse,
};
use lib_crypto::random::TryRandom;
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
};
use lib_sqlx::AsDb;
use lib_token::Attributes;

use super::super::{AuthorizeOutcome, ContinueOutcome, OAuth2Service};
use crate::oauth2::{
    AuthorizeFirstParams, PackedAuthorizeState, PackedTokenState, StateSecret, TokenSecret,
    store_token_secret,
};
use crate::test_utils::*;
use crate::web::cookie;

mod auth_code;
mod client_credentials;
mod handle_continue;
mod handle_first;
mod oidc_error;
mod refresh_token;

// =============================================================
// Общие helpers
// =============================================================

pub(super) fn attrs_for(tenant: TenantId) -> Attributes {
    Attributes {
        tenant_id: tenant,
        region: Region::Europe,
        trust_level: TrustLevel::User,
        flags: Flags(0),
        _reserved: 0,
    }
}

/// Собрать `PackedTokenState` + положить `TokenSecret` в Redis.
/// Возвращает `(code, verifier)`.
pub(super) async fn prepare_code(
    svc: &OAuth2Service,
    redis: &grapple_db::redis::Client,
    client: ClientId,
    user_id: UserId,
    tenant: TenantId,
    granted_perms: PermMask,
) -> (String, CodeVerifier) {
    let token_secret = TokenSecret::try_rand().unwrap();
    let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

    let state = PackedTokenState::new(
        client,
        user_id,
        RedirectUri::from_str("https://example.com/cb"),
        granted_perms,
        challenge,
        attrs_for(tenant),
        &token_secret,
    )
    .unwrap();

    let code = state.pack(svc.crypto()).unwrap();
    store_token_secret(redis, &state.nonce, &token_secret)
        .await
        .unwrap();

    (code, verifier)
}

/// Хелпер: `ClientSecret` из `&[u8]` (32 байта) через hex.
/// Так мы получаем **тот же** secret, что захешировали в `hash_client_secret`.
pub(super) fn client_secret_from_bytes(bytes: &[u8]) -> ClientSecret {
    let hex_str = lib_crypto::hex::encode(bytes);
    ClientSecret::from_hex(&hex_str).expect("valid hex")
}

/// Собрать `PackedAuthorizeState` без user (только params + secret).
/// Нужно для тестов, где user ещё не привязан (prompt=none, login_required).
pub(super) fn make_state_no_user(
    cookies: &tower_cookies::Cookies,
    svc: &OAuth2Service,
    tenant: TenantId,
    client: ClientId,
    prompt: Prompt,
) -> String {
    let secret = StateSecret::try_rand().unwrap();
    cookie::set_auth_secret(cookies, &secret);

    let (_, challenge) = CodeChallengeMethod::S256.generate().unwrap();
    let params = AuthorizeFirstParams {
        client_id: client,
        response_type: lib_auth::ResponseType::Code,
        redirect_uri: RedirectUri::from_str("https://example.com/cb"),
        state: lib_auth::State::try_rand().unwrap(),
        prompt: Some(prompt),
        perms: None,
        nonce: None,
        code_challenge: challenge,
        code_challenge_method: CodeChallengeMethod::S256,
    };

    PackedAuthorizeState::new(params, tenant, &secret)
        .unwrap()
        .pack(svc.crypto())
        .unwrap()
}
