use super::{Error, Result, now_secs};
use crate::{UserDataMask, header::PayloadType, payload::PayloadTrait};
use lib_codec::Codec;
use lib_protocol::identifiers::{IdUuid, TokenId, UserId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, lib_codec::Codec)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub struct IdPayload {
    pub exp: i64,
    pub user_id: UserId,
    pub nonce: Option<u128>,
    pub jti: TokenId,
    pub data_mask: UserDataMask,
}

impl IdPayload {
    pub const SIZE: usize = size_of::<Self>();

    pub fn new(ttl_seconds: i64, user_id: UserId, data_mask: UserDataMask) -> Self {
        Self {
            exp: now_secs() + ttl_seconds,
            user_id,
            nonce: None,
            jti: TokenId::now_v7(),
            data_mask,
        }
    }

    #[inline]
    pub fn with_nonce(mut self, nonce: u128) -> Self {
        self.nonce = Some(nonce);
        self
    }

    #[inline]
    pub fn can_reveal(&self, field: UserDataMask) -> bool {
        self.data_mask.contains(field)
    }
}

impl PayloadTrait for IdPayload {
    #[inline]
    fn payload_type() -> PayloadType {
        PayloadType::Id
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

    fn make(ttl: i64) -> IdPayload {
        IdPayload::new(ttl, UserId::now_v7(), UserDataMask::BASIC)
    }

    #[test]
    fn creation() {
        let user_id = UserId::now_v7();
        let payload = IdPayload::new(3600, user_id, UserDataMask::BASIC);

        assert!(payload.jti.timestamp().is_some());
        assert_eq!(payload.user_id, user_id);
        assert_eq!(payload.data_mask, UserDataMask::BASIC);
        assert!(payload.nonce.is_none());
        assert!(payload.is_valid_now());
    }

    #[test]
    fn with_nonce() {
        let nonce = 0xABCD_1234_5678_9ABC_DEF0_1111_2222_3333_u128;
        let payload = make(3600).with_nonce(nonce);

        assert_eq!(payload.nonce, Some(nonce));
    }

    #[test]
    fn can_reveal_basic() {
        let payload = make(3600);

        assert!(payload.can_reveal(UserDataMask::NAME));
        assert!(payload.can_reveal(UserDataMask::EMAIL));
        assert!(payload.can_reveal(UserDataMask::PICTURE));
        assert!(!payload.can_reveal(UserDataMask::PHONE));
    }

    #[test]
    fn can_reveal_empty_mask_reveals_nothing() {
        let payload = IdPayload::new(3600, UserId::now_v7(), UserDataMask::NONE);

        assert!(!payload.can_reveal(UserDataMask::NAME));
        assert!(!payload.can_reveal(UserDataMask::EMAIL));
        assert!(!payload.can_reveal(UserDataMask::PHONE));
        assert!(!payload.can_reveal(UserDataMask::PICTURE));
    }

    #[test]
    fn can_reveal_specific_fields() {
        let mask = UserDataMask::NAME | UserDataMask::EMAIL;
        let payload = IdPayload::new(3600, UserId::now_v7(), mask);

        assert!(payload.can_reveal(UserDataMask::NAME));
        assert!(payload.can_reveal(UserDataMask::EMAIL));
        assert!(!payload.can_reveal(UserDataMask::PHONE));
        assert!(!payload.can_reveal(UserDataMask::PICTURE));
    }

    #[test]
    fn iat_matches_jti() {
        let payload = make(3600);

        assert!(payload.jti.timestamp().is_some());
        assert_eq!(payload.iat(), payload.jti.unix_seconds());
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
        assert!(!payload.is_valid_at(exp + 1));
    }

    #[test]
    fn is_valid_now_respects_exp() {
        let mut payload = make(3600);
        payload.exp = 0;

        assert!(!payload.is_valid_now());
        assert!(payload.is_expired(now_secs()));
        assert!(payload.remaining_ttl() < 0);
    }

    #[test]
    fn not_yet_valid_when_now_before_iat() {
        let payload = make(3600);
        let iat = payload.iat().unwrap();

        assert!(payload.is_not_yet_valid(iat - 1));
        assert!(!payload.is_not_yet_valid(iat + 1));
    }

    #[test]
    fn ttl_seconds_matches_exp_minus_now() {
        let payload = make(3600);
        let now = payload.exp - 100;

        assert_eq!(payload.ttl_seconds(now), Some(100));
    }

    #[test]
    fn validate_rejects_nil_jti() {
        let mut payload = make(3600);
        payload.jti = TokenId::nil();

        assert!(matches!(payload.validate(), Err(Error::InvalidToken(_))));
    }

    #[test]
    fn serde_roundtrip_preserves_everything() {
        let nonce = 42_u128;
        let payload = IdPayload::new(3600, UserId::now_v7(), UserDataMask::BASIC).with_nonce(nonce);

        let bytes = payload.to_bytes().unwrap();
        let back = IdPayload::from_bytes(bytes).unwrap();

        assert_eq!(payload, back);
        assert_eq!(back.nonce, Some(nonce));
        assert_eq!(back.user_id, payload.user_id);
        assert_eq!(back.data_mask, payload.data_mask);
    }

    #[test]
    fn exp_time_matches_exp() {
        let payload = make(3600);
        let exp_time = payload
            .exp_time()
            .duration_since(lib_utils::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        assert_eq!(exp_time, payload.exp);
    }

    #[test]
    fn iat_time_matches_iat() {
        let payload = make(3600);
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

        let payload = make(3600);
        let v = payload.to_bytes().unwrap().to_vec();
        let mut buf = BytesMut::with_capacity(v.len());
        payload.write_buf(&mut buf).unwrap();

        assert_eq!(&buf[..], &v[..]);
    }

    #[test]
    fn zero_ttl_is_already_expired() {
        let payload = IdPayload::new(0, UserId::now_v7(), UserDataMask::BASIC);

        assert!(!payload.is_valid_now());
        assert!(payload.is_expired(now_secs()));
    }
}
