use super::{Error, Result, now_secs};
use crate::{Attributes, header::PayloadType, payload::PayloadTrait};
use lib_codec::Codec;
use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, IdUuid, SessionId, TenantId, TokenId, UserId},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, lib_codec::Codec)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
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
    pub const SIZE: usize = size_of::<Self>();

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
        Self::new(
            now_secs() + ttl_seconds,
            user_id,
            session_id,
            client_id,
            perm_mask,
            TokenId::now_v7(),
            attributes,
        )
    }

    #[inline]
    pub fn has_permission(&self, mask: PermMask) -> bool {
        self.perm_mask.has_all_mask(mask)
    }

    #[inline]
    pub fn tenant(&self) -> TenantId {
        self.attributes.tenant_id
    }

    #[inline]
    pub fn region(&self) -> Region {
        self.attributes.region
    }

    #[inline]
    pub fn trust_level(&self) -> TrustLevel {
        self.attributes.trust_level
    }

    #[inline]
    pub fn flags(&self) -> Flags {
        self.attributes.flags
    }

    #[inline]
    pub fn has_flag(&self, flag: Flags) -> bool {
        self.attributes.has_flag(flag)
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
    pub fn can_access_tenant_data(&self, target: TenantId) -> bool {
        self.attributes.can_access_tenant_data(target)
    }

    #[inline]
    pub fn attributes(&self) -> &Attributes {
        &self.attributes
    }
}

impl PayloadTrait for AccessPayload {
    #[inline]
    fn payload_type() -> PayloadType {
        PayloadType::Access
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
    use lib_protocol::crypto::random::Random;

    use super::*;
    use crate::payload::now_secs;

    fn make() -> AccessPayload {
        AccessPayload::now(
            3600,
            Some(UserId::now_v7()),
            SessionId::now_v7(),
            ClientId::now_v7(),
            PermMask::none(),
            Attributes::new(TenantId::rand()),
        )
    }

    #[test]
    fn creation() {
        let user_id = UserId::now_v7();
        let session_id = SessionId::now_v7();
        let client_id = ClientId::now_v7();
        let perm_mask = PermMask::from_bits(0b1010);
        let attributes = Attributes::new(TenantId::new(42));

        let payload = AccessPayload::now(
            3600,
            Some(user_id),
            session_id,
            client_id,
            perm_mask,
            attributes,
        );

        assert!(payload.jti.timestamp().is_some());
        assert_eq!(payload.user_id, Some(user_id));
        assert_eq!(payload.session_id, session_id);
        assert_eq!(payload.client_id, client_id);
        assert_eq!(payload.perm_mask, perm_mask);
        assert!(payload.is_valid_now());
        assert!(payload.remaining_ttl() > 3590 && payload.remaining_ttl() <= 3600);
        assert_eq!(payload.tenant(), TenantId::new(42));
    }

    #[test]
    fn anonymous_user() {
        let payload = AccessPayload::now(
            60,
            None,
            SessionId::now_v7(),
            ClientId::now_v7(),
            PermMask::none(),
            Attributes::new(TenantId::new(1)),
        );

        assert!(payload.user_id.is_none());
        assert!(payload.is_valid_now());
    }

    #[test]
    fn attributes_tenant_admin() {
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
    fn superuser_can_access_any_tenant() {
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
        assert!(payload.can_access_tenant_data(TenantId::new(999)));
    }

    #[test]
    fn permissions() {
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
    fn expired() {
        let mut payload = make();
        payload.exp = 0;

        assert!(!payload.is_valid_now());
        assert!(payload.is_expired(now_secs()));
        assert!(payload.remaining_ttl() < 0);
    }

    #[test]
    fn is_valid_at_boundaries() {
        let payload = make();
        let iat = payload.iat().unwrap();
        let exp = payload.exp();

        assert!(payload.is_valid_at(iat));
        assert!(payload.is_valid_at(exp - 1));
        assert!(!payload.is_valid_at(iat - 1));
        assert!(!payload.is_valid_at(exp));
    }

    #[test]
    fn validate_rejects_nil_jti() {
        let mut payload = make();
        payload.jti = TokenId::nil();

        assert!(matches!(payload.validate(), Err(Error::InvalidToken(_))));
    }

    #[test]
    fn serde_roundtrip() {
        let payload = make();
        let back = AccessPayload::from_bytes(payload.to_bytes().unwrap()).unwrap();
        assert_eq!(payload, back);
    }

    #[test]
    fn write_buf_matches_to_vec() {
        use bytes::BytesMut;

        let payload = make();
        let v = payload.to_bytes().unwrap().to_vec();
        let mut buf = BytesMut::with_capacity(v.len());
        payload.write_buf(&mut buf).unwrap();
        assert_eq!(&buf[..], &v[..]);
    }
}
