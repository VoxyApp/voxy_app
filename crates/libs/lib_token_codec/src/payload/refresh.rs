use super::{Error, Result, now_secs};
use crate::{header::PayloadType, payload::PayloadTrait};
use lib_codec::Codec;
use lib_protocol::{
    crypto::secret::Secret32,
    identifiers::{ClientId, IdUuid, SessionId, TenantId, TokenId, UserId},
};

#[derive(Clone, PartialEq, Eq, lib_codec::Codec)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub struct RefreshPayload {
    pub exp: i64,
    pub user_id: Option<UserId>,
    pub session_id: SessionId,
    pub client_id: ClientId,
    pub tenant_id: TenantId,
    pub secret: Secret32,
    pub jti: TokenId,
}

// Ручной Debug: redact секрет, чтобы не утёк в логи.
impl std::fmt::Debug for RefreshPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshPayload")
            .field("exp", &self.exp)
            .field("user_id", &self.user_id)
            .field("session_id", &self.session_id)
            .field("client_id", &self.client_id)
            .field("tenant_id", &self.tenant_id)
            .field("secret", &"<redacted>")
            .field("jti", &self.jti)
            .finish()
    }
}

impl RefreshPayload {
    pub const SIZE: usize = size_of::<Self>();

    pub fn new(
        ttl_seconds: i64,
        user_id: Option<UserId>,
        session_id: SessionId,
        client_id: ClientId,
        tenant_id: TenantId,
        secret: Secret32,
    ) -> Self {
        Self {
            exp: now_secs() + ttl_seconds,
            user_id,
            session_id,
            client_id,
            tenant_id,
            secret,
            jti: TokenId::now_v7(),
        }
    }
}

impl PayloadTrait for RefreshPayload {
    #[inline]
    fn payload_type() -> PayloadType {
        PayloadType::Refresh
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

    fn make(ttl: i64) -> RefreshPayload {
        RefreshPayload::new(
            ttl,
            Some(UserId::now_v7()),
            SessionId::now_v7(),
            ClientId::now_v7(),
            TenantId::new(4),
            Secret32::from_bytes([0xAB; 32]),
        )
    }

    #[test]
    fn creation() {
        let user_id = Some(UserId::now_v7());
        let session_id = SessionId::now_v7();
        let client_id = ClientId::now_v7();
        let tenant_id = TenantId::new(4);
        let secret = Secret32::from_bytes([0xAB; 32]);

        let payload = RefreshPayload::new(
            30 * 24 * 3600,
            user_id,
            session_id,
            client_id,
            tenant_id,
            secret.clone(),
        );

        assert!(payload.jti.timestamp().is_some());
        assert_eq!(payload.user_id, user_id);
        assert_eq!(payload.session_id, session_id);
        assert_eq!(payload.client_id, client_id);
        assert_eq!(payload.tenant_id, tenant_id);
        assert_eq!(payload.secret, secret);
        assert!(payload.is_valid_now());
    }

    #[test]
    fn anonymous_user() {
        let payload = RefreshPayload::new(
            3600,
            None,
            SessionId::now_v7(),
            ClientId::now_v7(),
            TenantId::new(1),
            Secret32::zeroed(),
        );

        assert!(payload.user_id.is_none());
        assert!(payload.is_valid_now());
    }

    #[test]
    fn expired() {
        let mut payload = make(300);
        payload.exp = 0;

        assert!(!payload.is_valid_now());
        assert!(payload.is_expired(now_secs()));
        assert!(payload.remaining_ttl() < 0);
    }

    #[test]
    fn is_valid_at_boundaries() {
        let payload = make(300);
        let iat = payload.iat().unwrap();
        let exp = payload.exp();

        assert!(payload.is_valid_at(iat));
        assert!(payload.is_valid_at(exp - 1));
        assert!(!payload.is_valid_at(iat - 1));
        assert!(!payload.is_valid_at(exp));
    }

    #[test]
    fn validate_rejects_nil_jti() {
        let mut payload = make(300);
        payload.jti = TokenId::nil();

        assert!(matches!(payload.validate(), Err(Error::InvalidToken(_))));
    }

    #[test]
    fn serde_roundtrip_preserves_secret() {
        let secret = Secret32::from_bytes([0xEF; 32]);
        let payload = RefreshPayload::new(
            3600,
            Some(UserId::now_v7()),
            SessionId::now_v7(),
            ClientId::now_v7(),
            TenantId::new(11),
            secret.clone(),
        );

        let back = RefreshPayload::from_bytes(payload.to_bytes().unwrap()).unwrap();
        assert_eq!(payload, back);
        assert_eq!(back.secret, secret);
    }

    #[test]
    fn debug_redacts_secret() {
        let payload = make(300);
        let s = format!("{payload:?}");

        assert!(s.contains("<redacted>"), "Debug output: {s}");
        assert!(!s.contains("171"), "secret leaked: {s}"); // 0xAB = 171
    }

    #[test]
    fn write_buf_matches_to_vec() {
        use bytes::BytesMut;

        let payload = make(300);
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
