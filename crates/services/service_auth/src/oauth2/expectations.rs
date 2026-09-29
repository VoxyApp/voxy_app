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

/// Полные ожидания для `PackedAuthorizeState`, включая user.
///
/// Используется там, где user уже известен:
/// `POST /login`, `GET/POST /authorize/confirm`, `/authorize/continue`.
#[derive(Debug, Clone, Copy)]
pub struct AuthorizeUserExpectations<'a> {
    pub tenant_id: TenantId,
    pub secret: &'a StateSecret,
    pub user_id: UserId,
}

/// Ожидания при создании нового `PackedAuthorizeState` на `/authorize`.
///
/// Здесь мы ещё не распаковали state — валидируем, что он записан
/// с правильным tenant'ом.
#[derive(Debug, Clone, Copy)]
pub struct AuthorizeRequestExpectations {
    pub tenant_id: TenantId,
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
