use super::{Error, Result};
use crate::{header::PayloadType, payload::PayloadTrait};
use lib_protocol::identifiers::{IdUuid, SessionId, TokenId};
use serde::{Deserialize, Serialize};
use std::mem;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CsrfPayload {
    pub exp: i64,
    pub jti: TokenId,
    pub session_id: Option<SessionId>, // optional для привязки к сессии
}

impl CsrfPayload {
    pub const SIZE: usize = mem::size_of::<Self>();

    pub fn new(ttl_seconds: i64) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        Self {
            exp: now + ttl_seconds,
            jti: TokenId::now_v7(),
            session_id: None,
        }
    }

    pub fn with_session(mut self, session_id: SessionId) -> Self {
        self.session_id = Some(session_id);
        self
    }

    pub fn is_valid_now(&self) -> bool {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        now < self.exp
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
}

impl PayloadTrait for CsrfPayload {
    fn payload_type() -> PayloadType {
        PayloadType::Csrf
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
    fn test_csrf_payload_creation() {
        let payload = CsrfPayload::new(300); // 5 минут

        assert!(payload.jti.timestamp().is_some());
        assert!(payload.session_id.is_none());
        assert!(payload.is_valid_now());
    }

    #[test]
    fn test_csrf_payload_with_session() {
        let session_id = SessionId::from_u128(123456789);
        let payload = CsrfPayload::new(300).with_session(session_id);

        assert_eq!(payload.session_id, Some(session_id));
    }

    #[test]
    fn test_csrf_payload_expired() {
        let mut payload = CsrfPayload::new(300);
        payload.exp = 0;

        assert!(!payload.is_valid_now());
        assert!(payload.remaining_ttl() < 0);
    }
}
