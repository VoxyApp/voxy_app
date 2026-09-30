use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, SessionId, TenantId, UserId},
};
use lib_token::payload::AccessPayload;
use lib_token::{Attributes, payload::TmpPayload};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum CtxKind {
    Access,
    Tmp,
}

/// Request-scoped context, извлечённый из access-токена.
///
/// `Ctx` резолвится один раз в `mw_ctx_resolver` и кладётся в extensions.
/// Дальше хендлеры достают копию через `CtxW` extractor.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Ctx {
    pub kind: CtxKind,
    pub user_id: Option<UserId>,
    pub client_id: ClientId,
    pub session_id: Option<SessionId>,
    pub attributes: Attributes,
    pub perms: PermMask,
}

impl Ctx {
    /// Собрать `Ctx` из верифицированного access-токена.
    #[inline]
    pub fn from_access_payload(payload: &AccessPayload) -> Self {
        Self {
            kind: CtxKind::Access,
            user_id: payload.user_id,
            client_id: payload.client_id,
            session_id: Some(payload.session_id),
            attributes: payload.attributes,
            perms: payload.perm_mask,
        }
    }

    /// Собрать `Ctx` из верифицированного tmp-токена.
    #[inline]
    pub fn from_tmp_payload(payload: &TmpPayload) -> Self {
        Self {
            kind: CtxKind::Tmp,
            user_id: payload.user_id,
            client_id: payload.client_id,
            session_id: None,
            attributes: Attributes::new(payload.tenant_id),
            perms: PermMask::none(),
        }
    }

    /// Проверить, что тенант контекста совпадает с ожидаемым.
    ///
    /// Используется в хендлерах, где есть `Extension<TenantId>` из
    /// заголовка `X-Tenant-Id` — чтобы отсечь подмену между запросами.
    #[inline]
    pub fn validate_tenant(&self, expected: TenantId) -> Result<(), CtxError> {
        if self.tenant_id() != expected {
            tracing::warn!(
                expected = %expected,
                actual = %self.tenant_id(),
                "ctx tenant mismatch",
            );
            return Err(CtxError::TenantNotFound);
        }
        Ok(())
    }

    // ---- Getters ----------------------------------------------------------

    #[inline]
    pub const fn is_authenticated(&self) -> bool {
        matches!(self.kind, CtxKind::Access)
    }

    #[inline]
    pub const fn is_tmp(&self) -> bool {
        matches!(self.kind, CtxKind::Tmp)
    }

    #[inline]
    pub const fn user_id(&self) -> Option<UserId> {
        self.user_id
    }

    #[inline]
    pub const fn client_id(&self) -> ClientId {
        self.client_id
    }

    #[inline]
    pub const fn session_id(&self) -> Option<SessionId> {
        self.session_id
    }

    #[inline]
    pub const fn perms(&self) -> PermMask {
        self.perms
    }

    #[inline]
    pub const fn tenant_id(&self) -> TenantId {
        self.attributes.tenant_id
    }

    #[inline]
    pub const fn region(&self) -> Region {
        self.attributes.region
    }

    #[inline]
    pub const fn trust_level(&self) -> TrustLevel {
        self.attributes.trust_level
    }

    #[inline]
    pub const fn flags(&self) -> Flags {
        self.attributes.flags
    }

    // ---- Perm checks ------------------------------------------------------

    #[inline]
    pub const fn has_perms(&self, required: PermMask) -> bool {
        self.perms.has_all_mask(required)
    }

    #[inline]
    pub const fn has_any_perm(&self, required: PermMask) -> bool {
        self.perms.has_any_mask(required)
    }

    #[inline]
    pub fn is_superuser(&self) -> bool {
        self.attributes.is_superuser()
    }

    #[inline]
    pub fn is_tenant_admin(&self) -> bool {
        self.attributes.is_tenant_admin()
    }

    #[inline]
    pub const fn has_flag(&self, flag: Flags) -> bool {
        self.attributes.has_flag(flag)
    }

    #[inline]
    pub fn can_access_tenant_data(&self, target: TenantId) -> bool {
        self.attributes.can_access_tenant_data(target)
    }
}

/// Ошибки резолва `Ctx` из запроса.
#[derive(Debug, Clone, Copy, thiserror::Error, strum_macros::AsRefStr)]
pub enum CtxError {
    #[error("no token provided")]
    NoToken,

    #[error("invalid token")]
    InvalidToken,

    #[error("token expired")]
    Expired,

    #[error("client is not allowed")]
    ClientNotAllowed,

    #[error("tenant not found")]
    TenantNotFound,

    #[error("ctx not present in request extensions")]
    NotInRequestExt,
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_protocol::{
        Flags, PermMask, Region, TrustLevel,
        identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
    };

    fn sample_payload() -> AccessPayload {
        AccessPayload {
            exp: i64::MAX,
            user_id: Some(UserId::now_v7()),
            session_id: SessionId::now_v7(),
            client_id: ClientId::now_v7(),
            perm_mask: PermMask::from_bits(0b1011),
            jti: lib_protocol::identifiers::TokenId::now_v7(),
            attributes: Attributes {
                tenant_id: TenantId::new(7),
                region: Region::Russia,
                trust_level: TrustLevel::User,
                flags: Flags::EMAIL_VERIFIED,
                _reserved: 0,
            },
        }
    }

    #[test]
    fn ctx_from_payload_roundtrip() {
        let p = sample_payload();
        let ctx = Ctx::from_access_payload(&p);

        assert_eq!(ctx.user_id(), p.user_id);
        assert_eq!(ctx.client_id(), p.client_id);
        assert_eq!(ctx.session_id(), Some(p.session_id));
        assert_eq!(ctx.perms(), p.perm_mask);
        assert_eq!(ctx.tenant_id(), TenantId::new(7));
        assert_eq!(ctx.region(), Region::Russia);
        assert_eq!(ctx.trust_level(), TrustLevel::User);
        assert!(ctx.has_flag(Flags::EMAIL_VERIFIED));
    }

    #[test]
    fn ctx_perm_checks() {
        let mut p = sample_payload();
        p.perm_mask = PermMask::from_bits(0b1011);
        let ctx = Ctx::from_access_payload(&p);

        assert!(ctx.has_perms(PermMask::from_bits(0b1000)));
        assert!(ctx.has_perms(PermMask::from_bits(0b1011)));
        assert!(!ctx.has_perms(PermMask::from_bits(0b1111)));
        assert!(!ctx.has_any_perm(PermMask::from_bits(0b0100)));
        assert!(!ctx.has_any_perm(PermMask::from_bits(0b0100_0000)));
    }
}
