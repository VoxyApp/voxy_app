use super::{Error, Result, now_secs};
use crate::{header::PayloadType, payload::PayloadTrait};
use lib_codec::Codec;
use lib_protocol::identifiers::{IdUuid, SessionId, TokenId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, lib_codec::Codec)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub struct CsrfPayload {
    pub exp: i64,
    pub jti: TokenId,
    pub session_id: Option<SessionId>,
}

impl CsrfPayload {
    pub const SIZE: usize = size_of::<Self>();

    pub fn new(ttl_seconds: i64) -> Self {
        Self {
            exp: now_secs() + ttl_seconds,
            jti: TokenId::now_v7(),
            session_id: None,
        }
    }

    #[inline]
    pub fn with_session(mut self, session_id: SessionId) -> Self {
        self.session_id = Some(session_id);
        self
    }

    #[inline]
    pub fn session(&self) -> Option<SessionId> {
        self.session_id
    }
}

impl PayloadTrait for CsrfPayload {
    #[inline]
    fn payload_type() -> PayloadType {
        PayloadType::Csrf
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

    fn make(ttl: i64) -> CsrfPayload {
        CsrfPayload::new(ttl)
    }

    #[test]
    fn creation() {
        let payload = make(300);

        assert!(payload.jti.timestamp().is_some());
        assert!(payload.session_id.is_none());
        assert!(payload.is_valid_now());
        assert!(payload.remaining_ttl() > 0);
    }

    #[test]
    fn with_session() {
        let session_id = SessionId::from_u128(123456789);
        let payload = make(300).with_session(session_id);

        assert_eq!(payload.session_id, Some(session_id));
        assert_eq!(payload.session(), Some(session_id));
    }

    #[test]
    fn expired() {
        let mut payload = make(300);
        payload.exp = 0;

        assert!(!payload.is_valid_now());
        assert!(payload.remaining_ttl() < 0);
        assert!(payload.is_expired(now_secs()));
    }

    #[test]
    fn iat_matches_jti() {
        let payload = make(300);

        assert!(payload.jti.timestamp().is_some());
        assert_eq!(payload.iat(), payload.jti.unix_seconds());
    }

    #[test]
    fn is_valid_at_uses_iat_and_exp() {
        let payload = make(300);
        let iat = payload.iat().unwrap();
        let exp = payload.exp();

        assert!(payload.is_valid_at(iat));
        assert!(payload.is_valid_at(iat + 1));
        assert!(payload.is_valid_at(exp - 1));
        assert!(!payload.is_valid_at(iat - 1));
        assert!(!payload.is_valid_at(exp));
        assert!(!payload.is_valid_at(exp + 1));
    }

    #[test]
    fn is_valid_now_matches_is_valid_at_now() {
        let payload = make(300);
        let now = now_secs();

        assert_eq!(payload.is_valid_now(), payload.is_valid_at(now));
    }

    #[test]
    fn is_not_yet_valid_boundary() {
        let payload = make(300);
        let iat = payload.iat().unwrap();

        assert!(payload.is_not_yet_valid(iat - 1));
        assert!(!payload.is_not_yet_valid(iat));
        assert!(!payload.is_not_yet_valid(iat + 1));
    }

    #[test]
    fn ttl_seconds_matches_exp_minus_now() {
        let payload = make(300);
        let now = payload.exp - 100;

        assert_eq!(payload.ttl_seconds(now), Some(100));
    }

    #[test]
    fn is_expired_boundary() {
        let payload = make(300);

        assert!(!payload.is_expired(payload.exp - 1));
        assert!(payload.is_expired(payload.exp));
        assert!(payload.is_expired(payload.exp + 1));
    }

    #[test]
    fn validate_rejects_nil_jti() {
        let mut payload = make(300);
        payload.jti = TokenId::nil();

        assert!(matches!(payload.validate(), Err(Error::InvalidToken(_))));
    }

    #[test]
    fn serde_roundtrip_with_session() {
        let session_id = SessionId::now_v7();
        let payload = make(300).with_session(session_id);

        let bytes = payload.to_bytes().unwrap();
        let back = CsrfPayload::from_bytes(bytes).unwrap();

        assert_eq!(payload, back);
        assert_eq!(back.session_id, Some(session_id));
    }

    #[test]
    fn serde_roundtrip_without_session() {
        let payload = make(300);

        let bytes = payload.to_bytes().unwrap();
        let back = CsrfPayload::from_bytes(bytes).unwrap();

        assert_eq!(payload, back);
        assert!(back.session_id.is_none());
    }

    #[test]
    fn exp_time_matches_exp() {
        let payload = make(300);
        let exp_time = payload
            .exp_time()
            .duration_since(lib_utils::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        assert_eq!(exp_time, payload.exp);
    }

    #[test]
    fn iat_time_matches_iat() {
        let payload = make(300);
        let iat_time = payload
            .iat_time()
            .unwrap()
            .duration_since(lib_utils::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        assert_eq!(iat_time, payload.iat().unwrap());
    }

    #[test]
    fn write_buf_matches_to_vec() {
        use bytes::BytesMut;

        let payload = make(300).with_session(SessionId::now_v7());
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
