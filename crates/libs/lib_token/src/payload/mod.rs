use super::Result;
use crate::{Error, header::PayloadType};
use bytes::{BufMut, Bytes, BytesMut};
use lib_protocol::identifiers::{IdUuid, TokenId};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fmt::Debug;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod access;
mod csrf;
mod id;
mod refresh;
mod tmp;

pub use access::AccessPayload;
pub use csrf::CsrfPayload;
pub use id::IdPayload;
pub use refresh::RefreshPayload;
pub use tmp::TmpPayload;

#[inline]
pub(crate) fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

pub trait PayloadTrait: Sized + Clone + Debug + Serialize + DeserializeOwned {
    fn payload_type() -> PayloadType;
    fn validate(&self) -> Result<()>;
    fn exp(&self) -> i64;
    fn jti(&self) -> &TokenId;

    #[inline]
    fn iat(&self) -> Option<i64> {
        self.jti().unix_seconds()
    }

    #[inline]
    fn is_valid_at(&self, now: i64) -> bool {
        match self.iat() {
            Some(iat) => iat <= now && now < self.exp(),
            None => false,
        }
    }

    #[inline]
    fn is_valid_now(&self) -> bool {
        self.is_valid_at(now_secs())
    }

    #[inline]
    fn is_expired(&self, now: i64) -> bool {
        self.exp() <= now
    }

    #[inline]
    fn is_not_yet_valid(&self, now: i64) -> bool {
        self.iat().is_some_and(|iat| iat > now)
    }

    #[inline]
    fn remaining_ttl(&self) -> i64 {
        self.exp() - now_secs()
    }

    #[inline]
    fn ttl_seconds(&self, now: i64) -> Option<i64> {
        Some(self.exp() - now)
    }

    fn iat_time(&self) -> Option<SystemTime> {
        self.iat()
            .map(|secs| UNIX_EPOCH + Duration::from_secs(secs.max(0) as u64))
    }

    fn exp_time(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(self.exp().max(0) as u64)
    }

    fn from_slice(data: &[u8]) -> Result<Self> {
        rmp_serde::from_slice(data).map_err(|_| Error::InvalidPayload)
    }

    fn from_bytes(bytes: Bytes) -> Result<Self> {
        Self::from_slice(&bytes)
    }

    fn to_vec(&self) -> Result<Vec<u8>> {
        rmp_serde::to_vec(self).map_err(|_| Error::SerializePayload)
    }

    fn to_bytes(&self) -> Result<Bytes> {
        Ok(Bytes::from(self.to_vec()?))
    }

    fn write_buf(&self, buf: &mut BytesMut) -> Result<()> {
        let v = self.to_vec()?;
        buf.extend_from_slice(&v);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Enum wrapper
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Payload {
    Access(AccessPayload),
    Refresh(RefreshPayload),
    Id(IdPayload),
    Csrf(CsrfPayload),
    Tmp(TmpPayload),
}

impl Payload {
    pub const fn payload_type(&self) -> PayloadType {
        match self {
            Payload::Access(_) => PayloadType::Access,
            Payload::Refresh(_) => PayloadType::Refresh,
            Payload::Id(_) => PayloadType::Id,
            Payload::Csrf(_) => PayloadType::Csrf,
            Payload::Tmp(_) => PayloadType::Tmp,
        }
    }

    pub const fn exp(&self) -> i64 {
        match self {
            Payload::Access(p) => p.exp,
            Payload::Refresh(p) => p.exp,
            Payload::Id(p) => p.exp,
            Payload::Csrf(p) => p.exp,
            Payload::Tmp(p) => p.exp,
        }
    }

    pub const fn jti(&self) -> &TokenId {
        match self {
            Payload::Access(p) => &p.jti,
            Payload::Refresh(p) => &p.jti,
            Payload::Id(p) => &p.jti,
            Payload::Csrf(p) => &p.jti,
            Payload::Tmp(p) => &p.jti,
        }
    }

    #[inline]
    pub fn iat(&self) -> Option<i64> {
        self.jti().unix_seconds()
    }

    #[inline]
    pub fn is_valid_at(&self, now: i64) -> bool {
        match self.iat() {
            Some(iat) => iat <= now && now < self.exp(),
            None => false,
        }
    }

    #[inline]
    pub fn is_valid_now(&self) -> bool {
        self.is_valid_at(now_secs())
    }

    #[inline]
    pub fn is_expired(&self, now: i64) -> bool {
        self.exp() <= now
    }

    #[inline]
    pub fn is_not_yet_valid(&self, now: i64) -> bool {
        self.iat().is_some_and(|iat| iat > now)
    }

    #[inline]
    pub fn remaining_ttl(&self) -> i64 {
        self.exp() - now_secs()
    }

    #[inline]
    pub fn ttl_seconds(&self, now: i64) -> Option<i64> {
        Some(self.exp() - now)
    }

    pub fn iat_time(&self) -> Option<SystemTime> {
        self.iat()
            .map(|secs| UNIX_EPOCH + Duration::from_secs(secs.max(0) as u64))
    }

    pub fn exp_time(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(self.exp().max(0) as u64)
    }

    pub fn validate(&self) -> Result<()> {
        match self {
            Payload::Access(p) => p.validate(),
            Payload::Refresh(p) => p.validate(),
            Payload::Id(p) => p.validate(),
            Payload::Csrf(p) => p.validate(),
            Payload::Tmp(p) => p.validate(),
        }
    }

    #[inline]
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        rmp_serde::to_vec(self).map_err(|_| Error::SerializePayload)
    }

    #[inline]
    pub fn to_bytes(&self) -> Result<Bytes> {
        Ok(Bytes::from(self.to_vec()?))
    }

    pub fn write_buf(&self, buf: &mut BytesMut) -> Result<()> {
        let v = self.to_vec()?;
        buf.extend_from_slice(&v);
        Ok(())
    }

    #[inline]
    pub fn from_slice(data: &[u8]) -> Result<Self> {
        rmp_serde::from_slice(data).map_err(|_| Error::InvalidPayload)
    }

    #[inline]
    pub fn from_bytes(bytes: Bytes) -> Result<Self> {
        Self::from_slice(&bytes)
    }

    // ---- accessors ----

    pub fn as_access(&self) -> Option<&AccessPayload> {
        if let Payload::Access(p) = self {
            Some(p)
        } else {
            None
        }
    }

    pub fn as_refresh(&self) -> Option<&RefreshPayload> {
        if let Payload::Refresh(p) = self {
            Some(p)
        } else {
            None
        }
    }

    pub fn as_id(&self) -> Option<&IdPayload> {
        if let Payload::Id(p) = self {
            Some(p)
        } else {
            None
        }
    }

    pub fn as_csrf(&self) -> Option<&CsrfPayload> {
        if let Payload::Csrf(p) = self {
            Some(p)
        } else {
            None
        }
    }

    pub fn as_tmp(&self) -> Option<&TmpPayload> {
        if let Payload::Tmp(p) = self {
            Some(p)
        } else {
            None
        }
    }

    pub fn into_access(self) -> Option<AccessPayload> {
        if let Payload::Access(p) = self {
            Some(p)
        } else {
            None
        }
    }
    pub fn into_refresh(self) -> Option<RefreshPayload> {
        if let Payload::Refresh(p) = self {
            Some(p)
        } else {
            None
        }
    }
    pub fn into_id(self) -> Option<IdPayload> {
        if let Payload::Id(p) = self {
            Some(p)
        } else {
            None
        }
    }
    pub fn into_csrf(self) -> Option<CsrfPayload> {
        if let Payload::Csrf(p) = self {
            Some(p)
        } else {
            None
        }
    }
    pub fn into_tmp(self) -> Option<TmpPayload> {
        if let Payload::Tmp(p) = self {
            Some(p)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attributes, UserDataMask};
    use lib_protocol::{
        PermMask,
        crypto::secret::Secret32,
        identifiers::{ClientId, SessionId, TenantId, UserId},
    };

    fn access() -> AccessPayload {
        AccessPayload::now(
            3600,
            Some(UserId::now_v7()),
            SessionId::now_v7(),
            ClientId::now_v7(),
            PermMask::from_bits(0b1010),
            Attributes::new(TenantId::new(42)),
        )
    }

    fn refresh() -> RefreshPayload {
        RefreshPayload::new(
            3600,
            Some(UserId::now_v7()),
            SessionId::now_v7(),
            ClientId::now_v7(),
            TenantId::new(42),
            Secret32::from_bytes([0xAB; 32]),
        )
    }

    fn id() -> IdPayload {
        IdPayload::new(3600, UserId::now_v7(), UserDataMask::BASIC)
    }

    fn csrf() -> CsrfPayload {
        CsrfPayload::new(300).with_session(SessionId::now_v7())
    }

    fn tmp() -> TmpPayload {
        TmpPayload::now(
            300,
            Some(UserId::now_v7()),
            TenantId::new(42),
            ClientId::now_v7(),
        )
    }

    fn all() -> [Payload; 5] {
        [
            Payload::Access(access()),
            Payload::Refresh(refresh()),
            Payload::Id(id()),
            Payload::Csrf(csrf()),
            Payload::Tmp(tmp()),
        ]
    }

    #[test]
    fn payload_type_matches_variant() {
        assert_eq!(
            Payload::Access(access()).payload_type(),
            PayloadType::Access
        );
        assert_eq!(
            Payload::Refresh(refresh()).payload_type(),
            PayloadType::Refresh
        );
        assert_eq!(Payload::Id(id()).payload_type(), PayloadType::Id);
        assert_eq!(Payload::Csrf(csrf()).payload_type(), PayloadType::Csrf);
        assert_eq!(Payload::Tmp(tmp()).payload_type(), PayloadType::Tmp);
    }

    #[test]
    fn all_payloads_valid_when_fresh() {
        for p in all() {
            assert!(p.is_valid_now(), "{:?} should be valid", p.payload_type());
            assert!(
                !p.is_expired(now_secs()),
                "{:?} should not be expired",
                p.payload_type()
            );
            assert!(
                p.remaining_ttl() > 0,
                "{:?} ttl should be > 0",
                p.payload_type()
            );
            assert!(
                p.iat().is_some(),
                "{:?} iat should be from UUIDv7",
                p.payload_type()
            );
        }
    }

    #[test]
    fn all_payloads_validate_ok_when_fresh() {
        for p in all() {
            p.validate()
                .unwrap_or_else(|e| panic!("validate failed for {:?}: {e:?}", p.payload_type()));
        }
    }

    #[test]
    fn all_payloads_expired_when_exp_in_past() {
        let mut a = access();
        a.exp = 0;
        let p = Payload::Access(a);
        assert!(!p.is_valid_now());
        assert!(p.is_expired(1));
        assert!(p.remaining_ttl() < 0);
    }

    #[test]
    fn iat_agrees_with_jti() {
        for p in all() {
            assert!(p.jti().timestamp().is_some(), "{:?}", p.payload_type());
            assert_eq!(p.iat(), p.jti().unix_seconds());
        }
    }

    #[test]
    fn payload_enum_serde_roundtrip() {
        for p in all() {
            let bytes = rmp_serde::to_vec(&p).unwrap();
            let back: Payload = rmp_serde::from_slice(&bytes).unwrap();
            assert_eq!(p, back, "roundtrip failed for {:?}", p.payload_type());
            assert_eq!(p.payload_type(), back.payload_type());
        }
    }

    #[test]
    fn payload_trait_roundtrip_each_variant() {
        let a = access();
        assert_eq!(a, AccessPayload::from_slice(&a.to_vec().unwrap()).unwrap());

        let r = refresh();
        assert_eq!(r, RefreshPayload::from_slice(&r.to_vec().unwrap()).unwrap());

        let i = id();
        assert_eq!(i, IdPayload::from_slice(&i.to_vec().unwrap()).unwrap());

        let c = csrf();
        assert_eq!(c, CsrfPayload::from_slice(&c.to_vec().unwrap()).unwrap());

        let t = tmp();
        assert_eq!(t, TmpPayload::from_slice(&t.to_vec().unwrap()).unwrap());
    }

    #[test]
    fn write_buf_matches_to_vec_for_every_variant() {
        fn check<P: PayloadTrait>(p: &P) {
            let v = p.to_vec().unwrap();
            let mut buf = BytesMut::with_capacity(v.len());
            p.write_buf(&mut buf).unwrap();
            assert_eq!(&buf[..], &v[..], "{:?}", P::payload_type());
        }

        check(&access());
        check(&refresh());
        check(&id());
        check(&csrf());
        check(&tmp());
    }

    #[test]
    fn payload_enum_write_buf_matches_to_vec() {
        for p in all() {
            let v = p.to_vec().unwrap();
            let mut buf = BytesMut::with_capacity(v.len());
            p.write_buf(&mut buf).unwrap();
            assert_eq!(&buf[..], &v[..], "{:?}", p.payload_type());
        }
    }

    #[test]
    fn from_slice_rejects_garbage() {
        assert!(AccessPayload::from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]).is_err());
        assert!(Payload::from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]).is_err());
    }

    #[test]
    fn as_accessors_only_match_own_variant() {
        let a = Payload::Access(access());
        assert!(a.as_access().is_some());
        assert!(a.as_refresh().is_none());
        assert!(a.as_id().is_none());
        assert!(a.as_csrf().is_none());
        assert!(a.as_tmp().is_none());

        let r = Payload::Refresh(refresh());
        assert!(r.as_refresh().is_some());
        assert!(r.as_access().is_none());

        assert!(Payload::Id(id()).as_id().is_some());
        assert!(Payload::Csrf(csrf()).as_csrf().is_some());
        assert!(Payload::Tmp(tmp()).as_tmp().is_some());
    }

    #[test]
    fn into_accessors_work() {
        assert!(Payload::Access(access()).into_access().is_some());
        assert!(Payload::Refresh(refresh()).into_refresh().is_some());
        assert!(Payload::Id(id()).into_id().is_some());
        assert!(Payload::Csrf(csrf()).into_csrf().is_some());
        assert!(Payload::Tmp(tmp()).into_tmp().is_some());

        assert!(Payload::Refresh(refresh()).into_access().is_none());
    }

    #[test]
    fn all_payloads_reject_nil_jti() {
        let mut a = access();
        a.jti = TokenId::nil();
        assert!(a.validate().is_err());

        let mut r = refresh();
        r.jti = TokenId::nil();
        assert!(r.validate().is_err());

        let mut i = id();
        i.jti = TokenId::nil();
        assert!(i.validate().is_err());

        let mut c = csrf();
        c.jti = TokenId::nil();
        assert!(c.validate().is_err());

        let mut t = tmp();
        t.jti = TokenId::nil();
        assert!(t.validate().is_err());
    }

    #[test]
    fn enum_validate_propagates_errors() {
        let mut a = access();
        a.jti = TokenId::nil();
        assert!(Payload::Access(a).validate().is_err());
    }

    #[test]
    fn is_valid_now_consistent_with_iat_and_exp() {
        for p in all() {
            let iat = p.iat().unwrap();
            let exp = p.exp();
            let now = now_secs();
            assert_eq!(p.is_valid_now(), iat <= now && now < exp);
        }
    }
}
