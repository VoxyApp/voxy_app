use super::{Error, Result};
use crate::{Attributes, header::PayloadType, payload::PayloadTrait};
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, IdUuid, SessionId, TenantId, TokenId, UserId},
};
use serde::{Deserialize, Serialize};
use std::mem;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccessPayload {
    pub exp: i64,
    pub user_id: Option<UserId>,
    pub session_id: SessionId,
    pub client_id: ClientId,
    pub perm_mask: PermMask,
    pub jti: TokenId,
    pub attributes: Attributes,
}

impl AccessPayload {
    pub const SIZE: usize = mem::size_of::<Self>();

    /// Create new access payload
    pub fn new(
        exp: i64,
        user_id: Option<UserId>,
        session_id: SessionId,
        client_id: ClientId,
        perm_mask: PermMask,
        jti: TokenId,
        attributes: Attributes,
    ) -> Self {
        Self {
            exp,
            user_id,
            session_id,
            client_id,
            perm_mask,
            jti,
            attributes,
        }
    }

    pub fn now(
        ttl_seconds: i64,
        user_id: Option<UserId>,
        session_id: SessionId,
        client_id: ClientId,
        perm_mask: PermMask,
        attributes: Attributes,
    ) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        Self::new(
            now + ttl_seconds,
            user_id,
            session_id,
            client_id,
            perm_mask,
            TokenId::now_v7(),
            attributes,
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
            None => false, // Если нет iat, считаем невалидным
        }
    }

    /// Check if has specific permission
    pub fn has_permission(&self, mask: PermMask) -> bool {
        self.perm_mask.has_all_mask(mask)
    }

    /// Get TTL in seconds
    pub fn ttl_seconds(&self, now: i64) -> Option<i64> {
        Some(self.exp - now)
    }

    pub fn tenant(&self) -> TenantId {
        self.attributes.tenant_id
    }

    pub fn region(&self) -> Region {
        self.attributes.region
    }

    pub fn trust_level(&self) -> TrustLevel {
        self.attributes.trust_level
    }

    pub fn flags(&self) -> Flags {
        self.attributes.flags
    }

    pub fn has_flag(&self, flag: Flags) -> bool {
        self.attributes.has_flag(flag)
    }

    pub fn is_superuser(&self) -> bool {
        self.attributes.is_superuser()
    }

    pub fn is_tenant_admin(&self) -> bool {
        self.attributes.is_tenant_admin()
    }

    pub fn can_access_tenant_data(&self, target: TenantId) -> bool {
        self.attributes.can_access_tenant_data(target)
    }

    // Получить все атрибуты
    pub fn attributes(&self) -> &Attributes {
        &self.attributes
    }
}

impl PayloadTrait for AccessPayload {
    fn payload_type() -> PayloadType {
        PayloadType::Access
    }

    fn validate(&self) -> Result<()> {
        // Проверяем что jti содержит timestamp (это UUID v7)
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
    use lib_protocol::crypto::random::Random;
    use lib_protocol::identifiers::{ClientId, SessionId, TenantId, UserId};
    use lib_protocol::{Flags, PermMask, Region, TrustLevel};

    #[test]
    fn test_access_payload_now() {
        let client_id = ClientId::now_v7();
        let user_id = UserId::now_v7();
        let session_id = SessionId::now_v7();
        let perm_mask = PermMask::from_bits(0b1010);

        let attributes = Attributes {
            tenant_id: TenantId::new(42),
            region: Region::Russia,
            trust_level: TrustLevel::User,
            flags: Flags(Flags::MFA_VERIFIED.0),
            _reserved: 0,
        };

        let payload = AccessPayload::now(
            3600,
            Some(user_id),
            session_id,
            client_id,
            perm_mask,
            attributes,
        );

        assert!(payload.jti.timestamp().is_some());
        assert!(payload.is_valid_now());
        assert!(payload.remaining_ttl() > 3590 && payload.remaining_ttl() <= 3600);
        assert_eq!(payload.tenant(), TenantId::new(42));
        assert_eq!(payload.trust_level(), TrustLevel::User);
    }

    #[test]
    fn test_access_payload_attributes() {
        let mut attributes = Attributes::new(TenantId::new(100));
        attributes.trust_level = TrustLevel::TenantAdmin;
        attributes.flags.set(Flags::MFA_VERIFIED);

        let payload = AccessPayload::now(
            3600,
            Some(UserId::now_v7()),
            SessionId::now_v7(),
            ClientId::now_v7(),
            PermMask::none(),
            attributes,
        );

        assert_eq!(payload.tenant(), TenantId::new(100));
        assert!(payload.is_tenant_admin());
        assert!(payload.has_flag(Flags::MFA_VERIFIED));
        assert!(payload.can_access_tenant_data(TenantId::new(100)));
        assert!(!payload.can_access_tenant_data(TenantId::new(200)));
    }

    #[test]
    fn test_superuser() {
        let mut attributes = Attributes::new(TenantId::new(0));
        attributes.trust_level = TrustLevel::SuperUser;

        let payload = AccessPayload::now(
            3600,
            Some(UserId::now_v7()),
            SessionId::now_v7(),
            ClientId::now_v7(),
            PermMask::none(),
            attributes,
        );

        assert!(payload.is_superuser());
        // Суперюзер может получить доступ к любому tenant
        assert!(payload.can_access_tenant_data(TenantId::new(999)));
    }

    #[test]
    fn test_access_payload_permissions() {
        let read = PermMask::from_bits(1 << 0);
        let write = PermMask::from_bits(1 << 1);

        let payload = AccessPayload::now(
            3600,
            Some(UserId::now_v7()),
            SessionId::now_v7(),
            ClientId::now_v7(),
            read | write,
            Attributes::new(TenantId::rand()),
        );

        assert!(payload.has_permission(read));
        assert!(payload.has_permission(write));
        assert!(!payload.has_permission(PermMask::from_bits(1 << 2)));
    }

    #[test]
    fn test_access_payload_expired() {
        let mut payload = AccessPayload::now(
            3600,
            Some(UserId::now_v7()),
            SessionId::now_v7(),
            ClientId::now_v7(),
            PermMask::none(),
            Attributes::new(TenantId::rand()),
        );

        payload.exp = 0;

        assert!(!payload.is_valid_now());
        assert!(payload.remaining_ttl() < 0);
    }

    #[test]
    fn test_size() {
        println!(
            "AccessPayload size: {} bytes",
            mem::size_of::<AccessPayload>()
        );
        println!("Attributes size: {} bytes", mem::size_of::<Attributes>());
    }
}
