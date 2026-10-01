//! `/authorize/confirm` — форма согласия (consent).
//!
//! Flow:
//!
//! ```text
//! GET  /authorize/confirm?packed=...
//!     │
//!     ├── unpack + validate (exp, cookie, tenant, user)
//!     ├── показать форму: client_id, granted_perms, кнопки Approve/Deny
//!     └── POST /authorize/confirm
//!             │
//!             ├── unpack + validate
//!             ├── approved_perms = то, что юзер выбрал (или granted_perms)
//!             ├── with_consent(approved_perms, &new_secret)   ← ротирует cookie
//!             └── 302 /authorize/continue?packed=...
//! ```

use std::sync::Arc;

use askama::Template;
use axum::{
    Extension, Form,
    extract::{Query, State},
    response::{Html, IntoResponse, Redirect, Response},
};
use lib_auth::{errors::MatchingError, utils::UriBuilder};
use lib_protocol::{PermMask, identifiers::TenantId};
use serde::Deserialize;
use tower_cookies::Cookies;
use tracing::debug;

use crate::error::{Error, Result};
use crate::oauth2::{PackedAuthorizeState, StateSecret, expectations::AuthorizeExpectations};
use crate::services::OAuth2Service;
use crate::web::cookie;
use crate::web::oauth2::htmx;

// =============================================================
// Данные для шаблона
// =============================================================

/// Одно право для отображения в форме.
///
/// Шаблон кладёт `bit` в `value=""` чекбокса (например, `value="64"`),
/// JS собирает `PermMask` из отмеченных битов.
#[derive(Debug)]
pub struct PermissionInfo {
    pub bit: u8,
    pub info: BitInfo,
}

/// Описание одного бита прав.
#[derive(Debug, Clone, Copy)]
pub struct BitInfo {
    name: &'static str,
    description: &'static str,
}

/// Полная страница — отдаётся на `GET /authorize/confirm`.
/// Внутри `{% include "confirm_form.html" %}`.
#[derive(Template)]
#[template(path = "confirm.html")]
pub struct ConfirmTemplate {
    pub client_id: String,
    pub packed: String,
    pub permissions: Vec<PermissionInfo>,
    pub error: Option<String>,
}

/// Фрагмент формы — то, что отдаём htmx на ошибке.
///
/// Отдельный шаблон, чтобы не тащить `<html><head><body>` в ответ.
/// `hx-swap="outerHTML"` заменит им всю форму целиком.
#[derive(Template)]
#[template(path = "confirm_form.html")]
pub struct ConfirmFormTemplate {
    pub packed: String,
    pub permissions: Vec<PermissionInfo>,
    pub error: Option<String>,
}

// =============================================================
// Query / Form
// =============================================================

/// Query для GET /authorize/confirm.
#[derive(Debug, Deserialize)]
pub struct ConfirmParams {
    pub packed: String,
}

/// Form для POST /authorize/confirm.
///
/// `PermMask` передаётся двумя `u64`-блоками:
/// - `perms_lo` — младшие 64 бита;
/// - `perms_hi` — старшие 64 бита.
///
/// `None`/`None` означает «одобрить всё, что было в `granted_perms`»
/// (упрощённый UX: юзер просто нажал Confirm, не снимая галочек).
///
/// Выбор `u64` вместо `u128`:
/// - `serde_json` не умеет `u128` без `arbitrary_precision`;
/// - `u64` — родной тип для JSON-чисел и для `Form`.
#[derive(Debug, Deserialize)]
pub struct ConfirmSubmit {
    pub packed: String,

    /// Младшие 64 бита `PermMask`. Отсутствует, если поле не отправлено.
    #[serde(default)]
    pub perms_lo: Option<u64>,

    /// Старшие 64 бита `PermMask`. Отсутствует, если поле не отправлено.
    #[serde(default)]
    pub perms_hi: Option<u64>,

    #[serde(default)]
    pub confirmed: bool,
}

impl ConfirmSubmit {
    /// Собрать `PermMask` из двух блоков.
    ///
    /// Возвращает `None`, если **оба** блока не отправлены — это значит
    /// «пользователь не выбрал ничего явно», и вызывающий должен взять
    /// `auth_state.granted_perms`.
    ///
    /// Если отправлен хотя бы один блок — собираем маску (отсутствующий
    /// блок считается нулём).
    pub fn approved_mask(&self) -> Option<PermMask> {
        match (self.perms_lo, self.perms_hi) {
            (None, None) => None,
            (lo, hi) => {
                let lo = lo.unwrap_or(0) as u128;
                let hi = hi.unwrap_or(0) as u128;
                Some(PermMask(lo | (hi << 64)))
            }
        }
    }
}

// =============================================================
// GET /authorize/confirm — показать форму
// =============================================================

pub async fn confirm_form(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    ctx: Result<crate::web::middleware::AuthorizeCtxW>,
    Query(params): Query<ConfirmParams>,
) -> Result<Response> {
    debug!("confirm_form");

    let auth_state = PackedAuthorizeState::unpack(&params.packed, oauth2_service.crypto())?;
    let secret = cookie::get_auth_secret(&cookies)?;

    auth_state.validate(AuthorizeExpectations {
        tenant_id,
        secret: &secret,
    })?;

    let ctx = ctx
        .map_err(|_| Error::CtxError(crate::ctx::CtxError::NoToken))?
        .0;

    if ctx.user_id().is_none() {
        return Err(Error::CtxError(crate::ctx::CtxError::NoToken));
    }

    if ctx.client_id() != auth_state.client_id() {
        return Err(Error::Auth(MatchingError::ClientIdNotMatching.into()));
    }
    if ctx.tenant_id() != auth_state.tenant_id() {
        return Err(Error::Auth(MatchingError::TenantIdNotMatching.into()));
    }

    // step должен быть AwaitingConsent — иначе нечего показывать
    match auth_state.step {
        crate::oauth2::AuthStep::AwaitingConsent { .. } => {}
        _ => {
            let url = UriBuilder::new("/authorize/continue")
                .with_packed_str(&params.packed)
                .build(false);
            return Ok(Redirect::to(&url).into_response());
        }
    }

    let permissions = describe_perms(auth_state.granted_perms);

    let tmpl = ConfirmTemplate {
        client_id: auth_state.client_id().to_string(),
        packed: params.packed,
        permissions,
        error: None,
    };

    Ok(Html(tmpl.render().map_err(|_| Error::RenderError)?).into_response())
}

// =============================================================
// POST /authorize/confirm — сабмит согласия (htmx)
// =============================================================

pub async fn confirm_submit(
    State(oauth2_service): State<Arc<OAuth2Service>>,
    Extension(tenant_id): Extension<TenantId>,
    cookies: Cookies,
    ctx: Result<crate::web::middleware::AuthorizeCtxW>,
    Form(form): Form<ConfirmSubmit>,
) -> Result<Response> {
    debug!("confirm_submit confirmed={}", form.confirmed);

    let auth_state = PackedAuthorizeState::unpack(&form.packed, oauth2_service.crypto())?;
    let secret = cookie::get_auth_secret(&cookies)?;

    auth_state.validate(AuthorizeExpectations {
        tenant_id,
        secret: &secret,
    })?;

    let ctx = ctx
        .map_err(|_| Error::CtxError(crate::ctx::CtxError::NoToken))?
        .0;

    if ctx.user_id().is_none() {
        return Err(Error::CtxError(crate::ctx::CtxError::NoToken));
    }

    if ctx.client_id() != auth_state.client_id() {
        return Err(Error::Auth(MatchingError::ClientIdNotMatching.into()));
    }
    if ctx.tenant_id() != auth_state.tenant_id() {
        return Err(Error::Auth(MatchingError::TenantIdNotMatching.into()));
    }

    // step должен быть AwaitingConsent — иначе нештатная ситуация
    let auth_level = match auth_state.step {
        crate::oauth2::AuthStep::AwaitingConsent { auth_level } => auth_level,
        _ => {
            return Err(Error::Auth(
                lib_auth::errors::AuthorizeError::InvalidState.into(),
            ));
        }
    };

    if !form.confirmed {
        return Ok(htmx::redirect(oauth2_service.oidc_error_url(
            auth_state.redirect_uri.clone(),
            "access_denied",
            Some("The user denied the consent"),
            &auth_state.original_state(),
        )?));
    }

    // `None` = «не выбрал ничего явно» → берём granted_perms из state.
    let approved = form.approved_mask().unwrap_or(auth_state.granted_perms);

    if approved.is_empty() {
        return Ok(htmx::redirect(oauth2_service.oidc_error_url(
            auth_state.redirect_uri.clone(),
            "access_denied",
            Some("The user denied all requested permissions"),
            &auth_state.original_state(),
        )?));
    }

    // переводим step в Ready + ротация
    let mut updated = auth_state;
    updated.granted_perms = approved;
    updated.is_confirmed = true;
    updated.step = crate::oauth2::AuthStep::Ready { auth_level };

    let new_secret = StateSecret::try_rand()?;
    cookie::set_auth_secret(&cookies, &new_secret);
    updated.rotate_secret(&new_secret)?;

    let packed = updated.pack(oauth2_service.crypto())?;

    Ok(htmx::redirect(format!(
        "/authorize/continue?packed={packed}"
    )))
}

// =============================================================
// Helpers
// =============================================================

/// Таблица описаний битов `PermMask`.
///
/// **Индекс = номер бита**, не порядковый номер. То есть если в
/// `PermMask` бит 5 — это `chat.send`, пишите `t[5] = ...`, а не `t[2]`.
///
/// Незаполненные биты остаются `UNKNOWN`.
const PERMS_TABLE: [BitInfo; 128] = {
    const UNKNOWN: BitInfo = BitInfo {
        name: "permission",
        description: "Permission granted by this client",
    };

    let mut t = [UNKNOWN; 128];

    t[0] = BitInfo {
        name: "user.read",
        description: "Read user data",
    };
    t[1] = BitInfo {
        name: "user.write",
        description: "Edit user data",
    };

    t
};

/// Превратить `PermMask` в список прав для формы.
///
/// Идёт **только по установленным битам** (`popcount` итераций),
/// описания берёт из `PERMS_TABLE` (O(1)).
pub fn describe_perms(mask: PermMask) -> Vec<PermissionInfo> {
    let mut bits = mask.to_bits();
    let mut out = Vec::with_capacity(bits.count_ones() as usize);

    while bits != 0 {
        let bit = bits.trailing_zeros() as u8;
        bits &= bits - 1; // сбросить младший установленный бит

        let info = PERMS_TABLE[bit as usize];

        out.push(PermissionInfo { bit, info });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // =============================================================
    // describe_perms
    // =============================================================

    #[test]
    fn describe_perms_empty() {
        let out = describe_perms(PermMask::none());
        assert!(out.is_empty());
    }

    #[test]
    fn describe_perms_single() {
        let out = describe_perms(PermMask::from_bits(1u128 << 3));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].bit, 3);
    }

    #[test]
    fn describe_perms_multiple() {
        let mask = (1u128 << 0) | (1u128 << 5) | (1u128 << 64) | (1u128 << 127);
        let out = describe_perms(PermMask(mask));

        let bits: Vec<u8> = out.iter().map(|p| p.bit).collect();
        assert_eq!(bits, vec![0, 5, 64, 127]);
    }

    #[test]
    fn describe_perms_full_has_128() {
        let out = describe_perms(PermMask::all());
        assert_eq!(out.len(), 128);
        for (i, p) in out.iter().enumerate() {
            assert_eq!(p.bit as usize, i);
        }
    }

    // =============================================================
    // approved_mask
    // =============================================================

    #[test]
    fn approved_mask_both_none() {
        let form = ConfirmSubmit {
            packed: String::new(),
            perms_lo: None,
            perms_hi: None,
            confirmed: true,
        };
        assert!(form.approved_mask().is_none());
    }

    #[test]
    fn approved_mask_lo_only() {
        let form = ConfirmSubmit {
            packed: String::new(),
            perms_lo: Some(0b1011),
            perms_hi: None,
            confirmed: true,
        };
        assert_eq!(form.approved_mask().unwrap().to_bits(), 0b1011);
    }

    #[test]
    fn approved_mask_hi_only() {
        let form = ConfirmSubmit {
            packed: String::new(),
            perms_lo: None,
            perms_hi: Some(0b1011),
            confirmed: true,
        };
        // 0b1011 << 64
        let expected = 0b1011u128 << 64;
        assert_eq!(form.approved_mask().unwrap().to_bits(), expected);
    }

    #[test]
    fn approved_mask_both() {
        let form = ConfirmSubmit {
            packed: String::new(),
            perms_lo: Some(0b1011),
            perms_hi: Some(0b0010),
            confirmed: true,
        };
        // 0b0010 << 64 | 0b1011
        let expected = (0b0010u128 << 64) | 0b1011;
        assert_eq!(form.approved_mask().unwrap().to_bits(), expected);
    }

    #[test]
    fn approved_mask_zero_is_some() {
        // Явный ноль отличается от «не выбрано»: Some(PermMask(0)).
        let form = ConfirmSubmit {
            packed: String::new(),
            perms_lo: Some(0),
            perms_hi: Some(0),
            confirmed: true,
        };
        assert_eq!(form.approved_mask().unwrap().to_bits(), 0);
    }
}
