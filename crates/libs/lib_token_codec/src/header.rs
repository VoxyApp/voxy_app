use lib_codec::Codec;
use lib_protocol::identifiers::KeyId;

#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, lib_codec::Codec)]
#[codec(mp, flat, transparent)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub struct Flags(pub u8);

impl Flags {
    pub const fn none() -> Self {
        Self(0)
    }

    pub const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u8 {
        self.0
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, lib_codec::Codec)]
#[codec(mp, flat, enum_repr = EnumRepr::Integer, discriminant = Discriminant::U8)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub enum Algorithm {
    Ed25519 = 1,
}

impl Algorithm {
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Ed25519),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, lib_codec::Codec)]
#[codec(mp, flat, enum_repr = EnumRepr::Integer, discriminant = Discriminant::U8)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub enum Version {
    V1 = 1,
}

impl Version {
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::V1),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, lib_codec::Codec)]
#[codec(mp, flat, enum_repr = EnumRepr::Integer, discriminant = Discriminant::U8)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub enum PayloadType {
    Access = 1,
    Refresh = 2,
    Id = 3,
    Csrf = 4,
    Tmp = 5,
}

impl PayloadType {
    #[inline(always)]
    #[cfg(test)]
    pub(crate) const fn all_types() -> [Self; 5] {
        [Self::Access, Self::Refresh, Self::Id, Self::Csrf, Self::Tmp]
    }

    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Access),
            2 => Some(Self::Refresh),
            3 => Some(Self::Id),
            4 => Some(Self::Csrf),
            5 => Some(Self::Tmp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, lib_codec::Codec)]
#[codec(flat)]
pub struct Header {
    pub version: Version,
    pub payload_type: PayloadType,
    pub algorithm: Algorithm,
    pub key_id: KeyId,
    pub flags: Flags,
}

impl Header {
    pub const SIZE: usize = <Self as lib_codec::FlatModel>::LEN;
}
