use crate::{
    tile::session::SessionDecodeError,
    types::{FrameId, MediaEpoch},
};

pub const FRAME_VERSION: u8 = 1;
pub const FRAME_HEADER_SIZE: usize = 10;

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FrameFlags(u8);

impl FrameFlags {
    pub const EMPTY: Self = Self(0);
    pub const KEYFRAME: Self = Self(0x01);

    pub const fn from_bits_truncate(bits: u8) -> Self {
        Self(bits & Self::KEYFRAME.0)
    }

    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn is_keyframe(self) -> bool {
        (self.0 & Self::KEYFRAME.0) != 0
    }
}

/// Заголовок кадра (10 байт):
/// `[version: u8][flags: u8][frame_id: u16 LE][epoch: u8][width: u16 LE][height: u16 LE][moves_len: u8]`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub version: u8,
    pub flags: FrameFlags,
    pub frame_id: FrameId,
    pub epoch: MediaEpoch,
    pub width: u16,
    pub height: u16,
    pub moves_len: u8,
}

impl FrameHeader {
    #[allow(unused)]
    pub const fn size() -> usize {
        FRAME_HEADER_SIZE
    }

    pub const fn new(
        is_keyframe: bool,
        frame_id: FrameId,
        epoch: MediaEpoch,
        width: u16,
        height: u16,
        moves_len: u8,
    ) -> Self {
        Self {
            version: FRAME_VERSION,
            flags: if is_keyframe {
                FrameFlags::KEYFRAME
            } else {
                FrameFlags::EMPTY
            },
            frame_id,
            epoch,
            width,
            height,
            moves_len,
        }
    }

    pub const fn to_bytes(&self) -> [u8; FRAME_HEADER_SIZE] {
        let id = self.frame_id.as_u16().to_le_bytes();
        let w = self.width.to_le_bytes();
        let h = self.height.to_le_bytes();

        [
            self.version,
            self.flags.bits(),
            id[0],
            id[1],
            self.epoch.as_u8(),
            w[0],
            w[1],
            h[0],
            h[1],
            self.moves_len,
        ]
    }

    pub const fn from_bytes(bytes: &[u8]) -> Result<Self, SessionDecodeError> {
        if bytes.len() < FRAME_HEADER_SIZE {
            return Err(SessionDecodeError::TruncatedFrame);
        }
        let version = bytes[0];
        if version != FRAME_VERSION {
            return Err(SessionDecodeError::UnsupportedVersion(version));
        }

        Ok(Self {
            version,
            flags: FrameFlags::from_bits_truncate(bytes[1]),
            frame_id: FrameId::new_masked(u16::from_le_bytes([bytes[2], bytes[3]])),
            epoch: MediaEpoch::new_masked(bytes[4]),
            width: u16::from_le_bytes([bytes[5], bytes[6]]),
            height: u16::from_le_bytes([bytes[7], bytes[8]]),
            moves_len: bytes[9],
        })
    }
}
