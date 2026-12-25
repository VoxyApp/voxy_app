use lib_protocol::Identity;

use crate::consts::{
    FRAME_ID_MASK, MEDIA_EPOCH_MASK, TILE_MODE_MASK, TILE_RAW_420_BYTES, TILE_RAW_444_BYTES,
    TILE_SUBHEADER_BYTES, TILE_X_MAX,
};
use crate::types::{FrameId, MediaEpoch, Micros, Pixels, Stride, TileCoord, TileX, TileY};

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    Bgra8 = 0,
    Nv12 = 1,
    I420 = 2,
    YCoCgR444 = 3,
}

impl PixelFormat {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Bgra8),
            1 => Some(Self::Nv12),
            2 => Some(Self::I420),
            3 => Some(Self::YCoCgR444),
            _ => None,
        }
    }

    pub const fn padded_frame_bytes(self, padded_w: Pixels, padded_h: Pixels) -> Option<usize> {
        let Some(pixels) = padded_w.as_usize().checked_mul(padded_h.as_usize()) else {
            return None;
        };
        match self {
            Self::Bgra8 => pixels.checked_mul(4),
            Self::Nv12 | Self::I420 => pixels.checked_add(pixels / 2),
            Self::YCoCgR444 => pixels.checked_mul(3),
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorSpace {
    Bt601 = 0,
    Bt709 = 1,
}

impl ColorSpace {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Bt601),
            1 => Some(Self::Bt709),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoCodecId {
    VoxyTile = 0x01,
    H264Hw = 0x02,
    Passthrough = 0x03,
}

impl VideoCodecId {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0x01 => Some(Self::VoxyTile),
            0x02 => Some(Self::H264Hw),
            0x03 => Some(Self::Passthrough),
            _ => None,
        }
    }
}

/// 2-битный режим кодирования тайла 32x16.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TileMode {
    /// YCoCg-R 4:4:4 + LZ4 (текст / UI, PSNR ~66 dB).
    Sub444 = 0,
    /// YCoCg-R 4:2:0 + LZ4.
    Sub420 = 1,
    /// Сырой YCoCg-R 4:2:0 (ровно 768 Б, 0 затрат LZ4 на декоде).
    Raw420 = 2,
    /// Битово-упакованный YCoCg-R 4:2:0 (Y5 Co4 Cg4 = ровно 448 Б, 0 затрат LZ4, 2 тайла в MTU).
    Packed420 = 3,
}

impl TileMode {
    #[inline(always)]
    pub const fn from_bits(bits: u8) -> Self {
        match bits & TILE_MODE_MASK {
            0 => Self::Sub444,
            1 => Self::Sub420,
            2 => Self::Raw420,
            _ => Self::Packed420,
        }
    }

    #[inline(always)]
    pub const fn raw_decoded_bytes(self) -> usize {
        match self {
            Self::Sub444 => TILE_RAW_444_BYTES,
            Self::Sub420 | Self::Raw420 | Self::Packed420 => TILE_RAW_420_BYTES,
        }
    }

    #[inline(always)]
    pub const fn is_compressed(self) -> bool {
        matches!(self, Self::Sub444 | Self::Sub420)
    }

    #[inline(always)]
    pub const fn is_incompressible_fallback(self) -> bool {
        matches!(self, Self::Raw420 | Self::Packed420)
    }
}

/// 4-байтный подзаголовок тайла VoxyTile (32 бита LE):
/// bits  0..11: frame_id (11 бит, 0..=2047)
/// bits 11..15: epoch    (4 бита, 0..=15)
/// bits 15..17: mode     (2 бита, TileMode)
/// bits 17..24: tile_x   (7 бит, 0..=127 -> до 4096 px)
/// bits 24..32: tile_y   (8 бит, 0..=255 -> до 4096 px)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileSubheader {
    pub frame_id: FrameId,
    pub epoch: MediaEpoch,
    pub mode: TileMode,
    pub coord: TileCoord,
}

impl TileSubheader {
    pub const SIZE: usize = TILE_SUBHEADER_BYTES;

    #[inline(always)]
    pub const fn to_le_bytes(self) -> [u8; Self::SIZE] {
        let word: u32 = (self.frame_id.as_u16() as u32 & FRAME_ID_MASK as u32)
            | ((self.epoch.as_u8() as u32 & MEDIA_EPOCH_MASK as u32) << 11)
            | ((self.mode as u32 & TILE_MODE_MASK as u32) << 15)
            | ((self.coord.x.as_u8() as u32 & TILE_X_MAX as u32) << 17)
            | ((self.coord.y.as_u8() as u32) << 24);
        word.to_le_bytes()
    }

    #[inline(always)]
    pub const fn from_le_bytes(bytes: [u8; Self::SIZE]) -> Self {
        let word = u32::from_le_bytes(bytes);
        let frame_id = FrameId::new_masked((word & FRAME_ID_MASK as u32) as u16);
        let epoch = MediaEpoch::new_masked(((word >> 11) & MEDIA_EPOCH_MASK as u32) as u8);
        let mode = TileMode::from_bits(((word >> 15) & TILE_MODE_MASK as u32) as u8);
        let x = TileX::new_masked(((word >> 17) & TILE_X_MAX as u32) as u8);
        let y = TileY::new_masked((word >> 24) as u8);
        Self {
            frame_id,
            epoch,
            mode,
            coord: TileCoord { x, y },
        }
    }

    #[inline(always)]
    pub const fn try_from_slice(slice: &[u8]) -> Option<Self> {
        if slice.len() < Self::SIZE {
            return None;
        }
        Some(Self::from_le_bytes([
            slice[0], slice[1], slice[2], slice[3],
        ]))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFrameMeta {
    pub width: Pixels,
    pub height: Pixels,
    pub padded_width: Pixels,
    pub padded_height: Pixels,
    pub stride: Stride,
    pub format: PixelFormat,
    pub color_space: ColorSpace,
    pub epoch: MediaEpoch,
    pub timestamp: Micros,
    pub identity: Identity,
}
