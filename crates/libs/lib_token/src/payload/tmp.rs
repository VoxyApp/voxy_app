use super::{Error, Result};
use crate::{header::PayloadType, payload::PayloadTrait};
use lib_protocol::identifiers::{ClientId, IdUuid, TenantId, TokenId, UserId};
use serde::{Deserialize, Serialize};
use std::mem;

/// tmp-токен — identity, выданная один раз после первичной аутентификации.
///
/// Несёт только то, что не меняется в течение authorize-flow:
/// `user_id`, `client_id`, `tenant_id`, `exp`, `jti`.
///
/// Изменяемое состояние flow (auth_level, factor_data, consent)
/// живёт в `PackedAuthorizeState.step`, не здесь.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TmpPayload {
    pub exp: i64,
    pub user_id: Option<UserId>,
    pub client_id: ClientId,
    pub tenant_id: TenantId,
    pub jti: TokenId,
}

impl TmpPayload {
    pub const SIZE: usize = mem::size_of::<Self>();

    /// Create new tmp payload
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
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        Self::new(
            now + ttl_seconds,
            user_id,
            tenant_id,
            client_id,
            TokenId::now_v7(),
        )
    }

    /// Check if token is currently valid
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

    /// Get remaining TTL
    pub fn remaining_ttl(&self) -> i64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        self.exp - now
    }

    /// Get issued at as SystemTime
    pub fn iat_time(&self) -> Option<std::time::SystemTime> {
        self.jti.timestamp().map(|ts| {
            let (secs, nanos) = ts.to_unix();
            std::time::UNIX_EPOCH + std::time::Duration::new(secs, nanos)
        })
    }

    /// Get expiration as SystemTime
    pub fn exp_time(&self) -> std::time::SystemTime {
        std::time::UNIX_EPOCH + std::time::Duration::new(self.exp as u64, 0)
    }

    /// Get issued at timestamp from jti (UUID v7)
    pub fn iat(&self) -> Option<i64> {
        self.jti.unix_seconds()
    }

    /// Check if token is expired
    pub fn is_expired(&self, now: i64) -> bool {
        self.exp <= now
    }

    /// Check if token is not yet valid (iat из jti)
    pub fn is_not_yet_valid(&self, now: i64) -> bool {
        match self.iat() {
            Some(iat) => iat > now,
            None => false,
        }
    }

    /// Get TTL in seconds
    pub fn ttl_seconds(&self, now: i64) -> Option<i64> {
        Some(self.exp - now)
    }

    pub fn tenant(&self) -> TenantId {
        self.tenant_id
    }

    pub fn client(&self) -> ClientId {
        self.client_id
    }

    pub fn user(&self) -> Option<UserId> {
        self.user_id
    }
}

impl PayloadTrait for TmpPayload {
    fn payload_type() -> PayloadType {
        PayloadType::Tmp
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
    use lib_protocol::identifiers::{ClientId, IdUuid, TenantId, UserId};

    #[test]
    fn test_tmp_payload_now() {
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
    fn test_tmp_payload_anonymous() {
        let client_id = ClientId::now_v7();
        let tenant_id = TenantId::new(42);

        let payload = TmpPayload::now(3600, None, tenant_id, client_id);

        assert!(payload.user().is_none());
        assert_eq!(payload.tenant(), tenant_id);
        assert_eq!(payload.client(), client_id);
    }

    #[test]
    fn test_tmp_payload_expired() {
        let mut payload = TmpPayload::now(
            3600,
            Some(UserId::now_v7()),
            TenantId::new(42),
            ClientId::now_v7(),
        );

        payload.exp = 0;

        assert!(!payload.is_valid_now());
        assert!(payload.remaining_ttl() < 0);
    }

    #[test]
    fn test_iat_from_jti() {
        let payload = TmpPayload::now(3600, None, TenantId::new(1), ClientId::now_v7());

        assert!(payload.iat().is_some());
        assert!(payload.iat_time().is_some());
    }

    #[test]
    fn test_validate_rejects_non_v7_jti() {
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
    fn test_size() {
        println!("TmpPayload size: {} bytes", mem::size_of::<TmpPayload>());
    }
}
