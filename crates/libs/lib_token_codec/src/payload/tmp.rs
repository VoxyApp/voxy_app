use super::{Error, Result, now_secs};
use crate::{header::PayloadType, payload::PayloadTrait};
use lib_codec::Codec;
use lib_protocol::identifiers::{ClientId, IdUuid, TenantId, TokenId, UserId};

/// tmp-токен — identity, выданная один раз после первичной аутентификации.
///
/// Несёт только то, что не меняется в течение authorize-flow:
/// `user_id`, `client_id`, `tenant_id`, `exp`, `jti`.
///
/// Изменяемое состояние flow (auth_level, factor_data, consent)
/// живёт в `PackedAuthorizeState.step`, не здесь.
#[derive(Clone, Copy, Debug, PartialEq, Eq, lib_codec::Codec)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub struct TmpPayload {
    pub exp: i64,
    pub user_id: Option<UserId>,
    pub client_id: ClientId,
    pub tenant_id: TenantId,
    pub jti: TokenId,
}

impl TmpPayload {
    pub const SIZE: usize = size_of::<Self>();

    pub fn new(
        exp: i64,
        user_id: Option<UserId>,
        tenant_id: TenantId,
        client_id: ClientId,
        jti: TokenId,
    ) -> Self {
        Self {
            exp,
            user_id,
            client_id,
            tenant_id,
            jti,
        }
    }

    pub fn now(
        ttl_seconds: i64,
        user_id: Option<UserId>,
        tenant_id: TenantId,
        client_id: ClientId,
    ) -> Self {
        Self::new(
            now_secs() + ttl_seconds,
            user_id,
            tenant_id,
            client_id,
            TokenId::now_v7(),
        )
    }

    #[inline]
    pub fn tenant(&self) -> TenantId {
        self.tenant_id
    }

    #[inline]
    pub fn client(&self) -> ClientId {
        self.client_id
    }

    #[inline]
    pub fn user(&self) -> Option<UserId> {
        self.user_id
    }
}

impl PayloadTrait for TmpPayload {
    #[inline]
    fn payload_type() -> PayloadType {
        PayloadType::Tmp
    }

    fn validate(&self) -> Result<()> {
        if self.jti.timestamp().is_none() {
            return Err(Error::InvalidToken("jti must be UUID v7".into()));
        }
        Ok(())
    }

    #[inline]
    fn exp(&self) -> i64 {
        self.exp
    }

    #[inline]
    fn jti(&self) -> &TokenId {
        &self.jti
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payload::now_secs;

    fn make(ttl: i64) -> TmpPayload {
        TmpPayload::now(
            ttl,
            Some(UserId::now_v7()),
            TenantId::new(42),
            ClientId::now_v7(),
        )
    }

    #[test]
    fn creation() {
        let client_id = ClientId::now_v7();
        let user_id = UserId::now_v7();
        let tenant_id = TenantId::new(42);

        let payload = TmpPayload::now(3600, Some(user_id), tenant_id, client_id);

        assert!(payload.jti.timestamp().is_some());
        assert!(payload.is_valid_now());
        assert!(payload.remaining_ttl() > 3590 && payload.remaining_ttl() <= 3600);
        assert_eq!(payload.tenant(), tenant_id);
        assert_eq!(payload.client(), client_id);
        assert_eq!(payload.user(), Some(user_id));
    }

    #[test]
    fn anonymous() {
        let client_id = ClientId::now_v7();
        let tenant_id = TenantId::new(42);

        let payload = TmpPayload::now(3600, None, tenant_id, client_id);

        assert!(payload.user().is_none());
        assert_eq!(payload.tenant(), tenant_id);
        assert_eq!(payload.client(), client_id);
    }

    #[test]
    fn expired() {
        let mut payload = make(3600);
        payload.exp = 0;

        assert!(!payload.is_valid_now());
        assert!(payload.remaining_ttl() < 0);
    }

    #[test]
    fn is_valid_at_boundaries() {
        let payload = make(3600);
        let iat = payload.iat().unwrap();
        let exp = payload.exp();

        assert!(payload.is_valid_at(iat));
        assert!(payload.is_valid_at(exp - 1));
        assert!(!payload.is_valid_at(iat - 1));
        assert!(!payload.is_valid_at(exp));
    }

    #[test]
    fn iat_from_jti() {
        let payload = TmpPayload::now(3600, None, TenantId::new(1), ClientId::now_v7());

        assert!(payload.iat().is_some());
        assert!(payload.iat_time().is_some());
        assert_eq!(payload.iat(), payload.jti.unix_seconds());
    }

    #[test]
    fn validate_rejects_non_v7_jti() {
        let payload = TmpPayload {
            exp: i64::MAX,
            user_id: None,
            client_id: ClientId::now_v7(),
            tenant_id: TenantId::new(1),
            jti: TokenId::nil(),
        };

        assert!(payload.validate().is_err());
    }

    #[test]
    fn serde_roundtrip() {
        let payload = make(3600);
        let back = TmpPayload::from_bytes(payload.to_bytes().unwrap()).unwrap();

        assert_eq!(payload, back);
        assert_eq!(back.user_id, payload.user_id);
        assert_eq!(back.tenant_id, payload.tenant_id);
        assert_eq!(back.client_id, payload.client_id);
    }

    #[test]
    fn write_buf_matches_to_vec() {
        use bytes::BytesMut;

        let payload = make(3600);
        let v = payload.to_bytes().unwrap().to_vec();
        let mut buf = BytesMut::with_capacity(v.len());
        payload.write_buf(&mut buf).unwrap();

        assert_eq!(&buf[..], &v[..]);
    }

    #[test]
    fn zero_ttl_is_already_expired() {
        let payload = make(0);

        assert!(!payload.is_valid_now());
        assert!(payload.is_expired(now_secs()));
    }
}
