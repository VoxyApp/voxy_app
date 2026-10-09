use lib_protocol::Identity;

use crate::datagram::{DatagramFlags, DatagramType, Slot};
use crate::{Error, Result};

// Константы для флагов и минимальных размеров
pub const DATAGRAM_HEADER_SIZE: usize = 16;

/// Максимальный размер payload одного датаграм-пакета.
/// 1200 (RFC 9000 minimum)
pub const MAX_PAYLOAD_SIZE: usize = MAX_DATAGRAM_SIZE - DATAGRAM_HEADER_SIZE;

/// Максимальный размер одного датаграм-пакета.
pub const MAX_DATAGRAM_SIZE: usize = 1200;

/// Заголовок датаграммы (16 байт)
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatagramHeader {
    pub typ: DatagramType,
    pub flags: DatagramFlags,
    pub identity: Identity,
    pub sequence: u32,
    pub timestamp: u32,
}

impl DatagramHeader {
    #[allow(unused)]
    pub const fn size() -> usize {
        DATAGRAM_HEADER_SIZE
    }

    pub const fn to_bytes(&self) -> [u8; DATAGRAM_HEADER_SIZE] {
        let mut bytes = [0u8; DATAGRAM_HEADER_SIZE];
        bytes[0] = self.typ.as_byte();
        bytes[1] = self.flags.bits();

        // Identity (Ssrc (4 байта) + Slot (2 байта))
        let identity_bytes = self.identity.to_le_bytes();

        bytes[2] = identity_bytes[0];
        bytes[3] = identity_bytes[1];
        bytes[4] = identity_bytes[2];
        bytes[5] = identity_bytes[3];
        bytes[6] = identity_bytes[4];
        bytes[7] = identity_bytes[5];

        // Sequence (4 байта)
        bytes[8] = (self.sequence & 0xFF) as u8;
        bytes[9] = ((self.sequence >> 8) & 0xFF) as u8;
        bytes[10] = ((self.sequence >> 16) & 0xFF) as u8;
        bytes[11] = ((self.sequence >> 24) & 0xFF) as u8;

        // Timestamp (4 байта)
        bytes[12] = (self.timestamp & 0xFF) as u8;
        bytes[13] = ((self.timestamp >> 8) & 0xFF) as u8;
        bytes[14] = ((self.timestamp >> 16) & 0xFF) as u8;
        bytes[15] = ((self.timestamp >> 24) & 0xFF) as u8;

        bytes
    }

    pub const fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < DATAGRAM_HEADER_SIZE {
            return Err(Error::InvalidDatagramHeader);
        }

        Ok(Self {
            typ: DatagramType::from_byte(bytes[0]),
            flags: DatagramFlags::from_bits_truncate(bytes[1]),
            identity: Identity::from_le_bytes([
                bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]),
            sequence: u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            timestamp: u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
        })
    }
}
