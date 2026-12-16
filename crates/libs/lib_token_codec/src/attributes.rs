use lib_codec::Codec;
use lib_protocol::{Flags, Region, TrustLevel, identifiers::TenantId};
use std::mem;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, lib_codec::Codec)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub struct Attributes {
    pub tenant_id: TenantId,     // 4 байта
    pub region: Region,          // 1 байт
    pub trust_level: TrustLevel, // 1 байт
    pub flags: Flags,            // 2 байта
    pub _reserved: u16,          // 2 байта
}

impl Attributes {
    pub const SIZE: usize = mem::size_of::<Self>();

    pub fn new(tenant_id: TenantId) -> Self {
        Self {
            tenant_id,
            ..Self::default()
        }
    }

    pub fn is_superuser(&self) -> bool {
        self.trust_level == TrustLevel::SuperUser
    }

    pub fn is_tenant_admin(&self) -> bool {
        self.trust_level >= TrustLevel::TenantAdmin
    }

    pub const fn has_flag(&self, flag: Flags) -> bool {
        self.flags.has(flag)
    }

    pub fn can_access_tenant_data(&self, target: TenantId) -> bool {
        self.is_superuser() || self.tenant_id == target
    }
}
