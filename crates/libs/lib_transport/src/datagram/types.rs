use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Not};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DatagramType {
    Voice = 0x01,
    Video = 0x02,
    Heartbeat = 0x03,
    Command = 0x04,
    Custom(u8),
}

impl DatagramType {
    pub const fn as_byte(&self) -> u8 {
        match self {
            DatagramType::Voice => 0x01,
            DatagramType::Video => 0x02,
            DatagramType::Heartbeat => 0x03,
            DatagramType::Command => 0x04,

            DatagramType::Custom(b) => *b,
        }
    }

    pub const fn from_byte(byte: u8) -> Self {
        match byte {
            0x01 => DatagramType::Voice,
            0x02 => DatagramType::Video,
            0x03 => DatagramType::Heartbeat,
            0x04 => DatagramType::Command,

            b => DatagramType::Custom(b),
        }
    }

    pub const fn priority(&self) -> u8 {
        match self {
            DatagramType::Command => 20,  // Высокий приоритет
            DatagramType::Voice => 10,    // Высокий приоритет
            DatagramType::Video => 5,     // Средний
            DatagramType::Heartbeat => 1, // Низкий

            _ => 0,
        }
    }
}

impl lib_codec::FlatModel for DatagramType {
    const LEN: usize = 1;
}
impl lib_codec::FixedFlat<1> for DatagramType {
    #[inline(always)]
    fn encode_fixed(&self, dst: &mut [u8; 1]) { dst[0] = self.as_byte(); }
    #[inline(always)]
    fn decode_fixed(src: &[u8; 1]) -> lib_codec::WireResult<Self> { Ok(Self::from_byte(src[0])) }
}
impl lib_codec::FlatEncode for DatagramType {
    #[inline]
    fn flat_encode(&self, w: &mut lib_codec::Writer) -> lib_codec::WireResult<()> {
        w.write_u8_flat(self.as_byte());
        Ok(())
    }
}
impl lib_codec::FlatDecode for DatagramType {
    #[inline]
    fn flat_decode(r: &mut lib_codec::Reader<'_>) -> lib_codec::WireResult<Self> {
        r.read_u8_flat().map(Self::from_byte)
    }
}

#[repr(transparent)]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub struct DatagramFlags(u8);

impl DatagramFlags {
    pub const NONE: Self = Self(0);
    pub const KEYFRAME: Self = Self(1 << 0); // 0x01
    pub const LAST_FRAGMENT: Self = Self(1 << 5); // 0x20
    pub const FEC: Self = Self(1 << 6); // 0x40
    pub const FRAGMENT: Self = Self(1 << 7); // 0x80

    #[inline(always)]
    pub const fn empty() -> Self {
        Self::NONE
    }

    #[inline(always)]
    pub const fn from_bits_truncate(bits: u8) -> Self {
        Self(bits)
    }

    #[inline(always)]
    pub const fn bits(&self) -> u8 {
        self.0
    }

    #[inline(always)]
    pub const fn contains(&self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline(always)]
    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    #[inline(always)]
    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }

    #[inline(always)]
    pub const fn is_fragment(&self) -> bool {
        self.contains(Self::FRAGMENT)
    }

    #[inline(always)]
    pub const fn is_last_fragment(&self) -> bool {
        self.contains(Self::LAST_FRAGMENT)
    }

    #[inline(always)]
    pub const fn is_keyframe(&self) -> bool {
        self.contains(Self::KEYFRAME)
    }

    #[inline(always)]
    pub const fn has_fec(&self) -> bool {
        self.contains(Self::FEC)
    }
}

impl lib_codec::FlatModel for DatagramFlags {
    const LEN: usize = 1;
}
impl lib_codec::FixedFlat<1> for DatagramFlags {
    #[inline(always)]
    fn encode_fixed(&self, dst: &mut [u8; 1]) { dst[0] = self.bits(); }
    #[inline(always)]
    fn decode_fixed(src: &[u8; 1]) -> lib_codec::WireResult<Self> { Ok(Self::from_bits_truncate(src[0])) }
}
impl lib_codec::FlatEncode for DatagramFlags {
    #[inline]
    fn flat_encode(&self, w: &mut lib_codec::Writer) -> lib_codec::WireResult<()> {
        w.write_u8_flat(self.bits());
        Ok(())
    }
}
impl lib_codec::FlatDecode for DatagramFlags {
    #[inline]
    fn flat_decode(r: &mut lib_codec::Reader<'_>) -> lib_codec::WireResult<Self> {
        r.read_u8_flat().map(Self::from_bits_truncate)
    }
}

// Позволяет писать DatagramFlags::FRAGMENT | DatagramFlags::LAST_FRAGMENT
impl BitOr for DatagramFlags {
    type Output = Self;

    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for DatagramFlags {
    #[inline(always)]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for DatagramFlags {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for DatagramFlags {
    #[inline(always)]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl Not for DatagramFlags {
    type Output = Self;

    #[inline(always)]
    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

impl From<u8> for DatagramFlags {
    #[inline(always)]
    fn from(val: u8) -> Self {
        Self(val)
    }
}

impl From<DatagramFlags> for u8 {
    #[inline(always)]
    fn from(flags: DatagramFlags) -> Self {
        flags.0
    }
}

impl std::fmt::Display for DatagramFlags {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#04x}", self.0)
    }
}
