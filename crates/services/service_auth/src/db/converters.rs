use lib_protocol::{
    Flags, PermMask, Region, TrustLevel,
    identifiers::{ClientId, IdUuid, SessionId, TenantId, UserId},
    uuid,
};
use std::collections::HashSet;
use std::hash::Hash;

pub fn user_id_convert_option(value: Option<uuid::Uuid>) -> Option<UserId> {
    value.map(user_id_convert)
}

pub fn vec_to_set_converter<T: Hash + Eq>(value: Vec<T>) -> HashSet<T> {
    value.into_iter().collect()
}

pub fn user_id_convert(value: uuid::Uuid) -> UserId {
    UserId::from_uuid(value)
}

pub fn session_id_convert(value: uuid::Uuid) -> SessionId {
    SessionId::from_uuid(value)
}

pub fn client_id_convert(value: uuid::Uuid) -> ClientId {
    ClientId::from_uuid(value)
}

pub fn region_convert(value: i16) -> Region {
    Region::try_from(value as u8).unwrap_or(Region::Unknown)
}

pub fn trust_level_convert(value: i16) -> TrustLevel {
    TrustLevel::try_from(value as u8).unwrap_or(TrustLevel::Guest)
}

pub const fn flags_convert(value: i32) -> Flags {
    Flags(value as u16)
}

pub const fn tenant_id_convert(value: i64) -> TenantId {
    TenantId::new(value as u32)
}

pub const fn perm_mask_convert(value: [u8; 16]) -> PermMask {
    PermMask::from_bytes(value)
}
