use super::{Error, Result};
use crate::{header::PayloadType, payload::PayloadTrait};
use lib_protocol::identifiers::{ClientId, IdUuid, SessionId, TenantId, TokenId, UserId};
use serde::{Deserialize, Serialize};
use std::mem;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RefreshPayload {
    pub exp: i64,
    pub user_id: Option<UserId>,
    pub session_id: SessionId,
    pub client_id: ClientId,
    pub tenant_id: TenantId,
    pub secret: [u8; 32],
    pub jti: TokenId,
}

impl RefreshPayload {
    pub const SIZE: usize = mem::size_of::<Self>();

    pub fn new(
        ttl_seconds: i64,
        user_id: Option<UserId>,
        session_id: SessionId,
        client_id: ClientId,
        tenant_id: TenantId,
        secret: [u8; 32],
    ) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        Self {
            exp: now + ttl_seconds,
            user_id,
            session_id,
            secret,
            client_id,
            tenant_id,
            jti: TokenId::now_v7(),
        }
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
}

impl PayloadTrait for RefreshPayload {
    fn payload_type() -> PayloadType {
        PayloadType::Refresh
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
    fn test_refresh_payload_creation() {
        let user_id = Some(UserId::now_v7());
        let session_id = SessionId::now_v7();
        let client_id = ClientId::now_v7();
        let tenant_id = TenantId::new(4);
        let secret = [0_u8; 32];

        let payload = RefreshPayload::new(
            30 * 24 * 3600,
            user_id,
            session_id,
            client_id,
            tenant_id,
            secret,
        );

        assert!(payload.jti.timestamp().is_some());
        assert_eq!(payload.user_id, user_id);
        assert_eq!(payload.session_id, session_id);
        assert_eq!(payload.tenant_id, tenant_id);
        assert_eq!(payload.client_id, client_id);
        assert_eq!(payload.secret, secret);
        assert!(payload.is_valid_now());
    }

    #[test]
    fn test_refresh_payload_expired() {
        let mut payload = RefreshPayload::new(
            30 * 24 * 3600,
            Some(UserId::now_v7()),
            SessionId::now_v7(),
            ClientId::now_v7(),
            TenantId::SERVICE,
            [0_u8; 32],
        );
        payload.exp = 0;

        assert!(!payload.is_valid_now());
        assert!(payload.remaining_ttl() < 0);
    }
}
