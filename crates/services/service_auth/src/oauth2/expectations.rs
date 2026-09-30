//! Ожидания (expectations) для валидации packed-state.
//!
//! Каждый шаг OAuth2-flow собирает свой набор ожиданий и передаёт в
//! `validate`-метод соответствующей структуры. Все проверки — в одном месте.
//!
//! Идея: `validate` — единственная точка входа. Компилятор заставляет
//! передать все поля expectations, поэтому забыть проверку невозможно.

use lib_auth::CodeVerifier;
use lib_protocol::identifiers::{ClientId, TenantId, UserId};

use crate::oauth2::{StateSecret, TokenSecret};

// =============================================================
// PackedAuthorizeState
// =============================================================

/// Минимальные ожидания для `PackedAuthorizeState`.
///
/// Используется на шагах, где user ещё не известен:
/// `GET /login`, `GET /authorize/confirm`.
#[derive(Debug, Clone, Copy)]
pub struct AuthorizeExpectations<'a> {
    /// Тенант, к которому должен принадлежать state.
    /// Берётся из `X-Tenant-Id` (уже резолвлен `mw_tenant`).
    pub tenant_id: TenantId,

    /// Cookie `auth_secret` — привязка state к браузеру.
    pub secret: &'a StateSecret,
}

// =============================================================
// PackedTokenState
// =============================================================

/// Ожидания для `PackedTokenState` на `/token`.
#[derive(Debug, Clone, Copy)]
pub struct TokenExpectations<'a> {
    pub tenant_id: TenantId,
    pub client_id: ClientId,
    pub code_verifier: &'a CodeVerifier,
}

// =============================================================
// SessionRefreshCheck
// =============================================================

/// Ожидания для `SessionRefreshCheck` при refresh-flow.
#[derive(Debug, Clone, Copy)]
pub struct SessionExpectations {
    pub tenant_id: TenantId,
    pub client_id: ClientId,
    pub user_id: Option<UserId>,
}
