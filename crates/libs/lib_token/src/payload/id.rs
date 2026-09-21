use super::{Error, Result};
use crate::{header::PayloadType, payload::PayloadTrait, UserDataMask};
use lib_protocol::identifiers::{IdUuid, TokenId, UserId};
use serde::{Deserialize, Serialize};
use std::mem;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct IdPayload {
    pub exp: i64,
    pub user_id: UserId,
    pub nonce: Option<u128>,
    pub jti: TokenId,
    pub data_mask: UserDataMask,
}

impl IdPayload {
    pub const SIZE: usize = mem::size_of::<Self>();

    pub fn new(ttl_seconds: i64, user_id: UserId, data_mask: UserDataMask) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        Self {
            exp: now + ttl_seconds,
            user_id,
            nonce: None,
            jti: TokenId::now_v7(),
            data_mask,
        }
    }

    pub fn with_nonce(mut self, nonce: u128) -> Self {
        self.nonce = Some(nonce);
        self
    }

    pub fn is_valid_now(&self) -> bool {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        match self.iat() {
            Some(iat) => iat <= now && now < self.exp,
            None => false,
        }
    }

    pub fn iat(&self) -> Option<i64> {
        self.jti.unix_seconds()
    }

    pub fn is_expired(&self, now: i64) -> bool {
        self.exp <= now
    }

    pub fn remaining_ttl(&self) -> i64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        self.exp - now
    }

    pub fn can_reveal(&self, field: UserDataMask) -> bool {
        self.data_mask.contains(field)
    }
}

impl PayloadTrait for IdPayload {
    fn payload_type() -> PayloadType {
        PayloadType::Id
    }

    fn validate(&self) -> Result<()> {
        if self.jti.timestamp().is_none() {
            return Err(Error::InvalidToken("jti must be UUID v7".into()));
        }
        Ok(())
    }

    fn exp(&self) -> i64 {
        self.exp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_id_payload_creation() {
        let user_id = UserId::now_v7();
        let data_mask = UserDataMask::BASIC;

        let payload = IdPayload::new(3600, user_id, data_mask);

        assert!(payload.jti.timestamp().is_some());
        assert_eq!(payload.user_id, user_id);
        assert_eq!(payload.data_mask, data_mask);
        assert!(payload.nonce.is_none());
        assert!(payload.is_valid_now());
    }

    #[test]
    fn test_id_payload_with_nonce() {
        let user_id = UserId::now_v7();
        let nonce = 123456789;
        let payload = IdPayload::new(3600, user_id, UserDataMask::BASIC).with_nonce(nonce);

        assert_eq!(payload.nonce, Some(nonce));
    }

    #[test]
    fn test_id_payload_data_mask() {
        let payload = IdPayload::new(3600, UserId::now_v7(), UserDataMask::BASIC);

        assert!(payload.can_reveal(UserDataMask::NAME));
        assert!(payload.can_reveal(UserDataMask::EMAIL));
        assert!(payload.can_reveal(UserDataMask::PICTURE));
        assert!(!payload.can_reveal(UserDataMask::PHONE));
    }
}
