use super::Result;
use crate::{Error, header::PayloadType};
use bytes::{BufMut, Bytes, BytesMut};
use lib_protocol::identifiers::{IdUuid, TokenId};
use serde::{Deserialize, Serialize};
use std::fmt::Debug;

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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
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

    pub const fn jti(&self) -> TokenId {
        match self {
            Payload::Access(p) => p.jti,
            Payload::Refresh(p) => p.jti,
            Payload::Id(p) => p.jti,
            Payload::Csrf(p) => p.jti,
            Payload::Tmp(p) => p.jti,
        }
    }

    pub fn iat(&self) -> Option<i64> {
        self.jti().unix_seconds()
    }

    pub fn is_valid_now(&self) -> bool {
        match self {
            Payload::Access(p) => p.is_valid_now(),
            Payload::Refresh(p) => p.is_valid_now(),
            Payload::Id(p) => p.is_valid_now(),
            Payload::Csrf(p) => p.is_valid_now(),
            Payload::Tmp(p) => p.is_valid_now(),
        }
    }

    pub fn is_expired(&self, now: i64) -> bool {
        self.exp() <= now
    }

    pub fn remaining_ttl(&self) -> i64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        self.exp() - now
    }

    // Доступ к специфичным полям
    pub fn as_access(&self) -> Option<&AccessPayload> {
        match self {
            Payload::Access(p) => Some(p),
            _ => None,
        }
    }

    pub fn as_refresh(&self) -> Option<&RefreshPayload> {
        match self {
            Payload::Refresh(p) => Some(p),
            _ => None,
        }
    }

    pub fn as_id(&self) -> Option<&IdPayload> {
        match self {
            Payload::Id(p) => Some(p),
            _ => None,
        }
    }

    pub fn as_tmp(&self) -> Option<&TmpPayload> {
        match self {
            Payload::Tmp(p) => Some(p),
            _ => None,
        }
    }

    pub fn into_access(self) -> Option<AccessPayload> {
        match self {
            Payload::Access(p) => Some(p),
            _ => None,
        }
    }

    // Валидация
    pub fn validate(&self) -> Result<()> {
        match self {
            Payload::Access(p) => p.validate(),
            Payload::Refresh(p) => p.validate(),
            Payload::Id(p) => p.validate(),
            Payload::Csrf(p) => p.validate(),
            Payload::Tmp(p) => p.validate(),
        }
    }
}

pub trait PayloadTrait:
    Sized + Clone + Copy + Debug + Serialize + for<'de> Deserialize<'de>
{
    const SIZE: usize = std::mem::size_of::<Self>();

    fn from_slice(data: &[u8]) -> Result<Self> {
        rmp_serde::from_slice(data).map_err(|_| Error::InvalidPayload)
    }

    fn from_bytes(bytes: Bytes) -> Result<Self> {
        Self::from_slice(&bytes)
    }

    /// Сериализует payload в MessagePack (возвращает Vec<u8>)
    fn to_vec(&self) -> Result<Vec<u8>> {
        rmp_serde::to_vec(self).map_err(|_| Error::SerializePayload)
    }

    /// Сериализует payload в MessagePack и возвращает Bytes
    fn to_bytes(&self) -> Result<Bytes> {
        Ok(Bytes::from(self.to_vec()?))
    }

    /// Сериализует payload в MessagePack и записывает в BytesMut
    fn write_buf(&self, buf: &mut BytesMut) -> Result<()> {
        // Используем rmp_serde::encode::write
        use rmp_serde::encode::write;

        let mut writer = buf.writer();
        write(&mut writer, self).map_err(|_| Error::SerializePayload)?;

        Ok(())
    }

    fn payload_type() -> PayloadType;

    fn validate(&self) -> Result<()>;

    fn exp(&self) -> i64;
}
