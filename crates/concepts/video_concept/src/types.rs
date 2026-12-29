use crate::consts::{
    FRAME_ID_MASK, MEDIA_EPOCH_MASK, PERMILLE_MAX, TILE_H_SHIFT, TILE_W_SHIFT, TILE_X_MAX,
    TILE_Y_MAX,
};
use crate::utils;

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pixels(pub u16);

impl Pixels {
    pub const fn as_u16(self) -> u16 {
        self.0
    }

    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }

    pub const fn padded_to_tile_w(self) -> Self {
        Self(utils::align_up_tile_w(self.0))
    }

    pub const fn padded_to_tile_h(self) -> Self {
        Self(utils::align_up_tile_h(self.0))
    }

    pub const fn tile_count_x(self) -> TileCount {
        TileCount(self.padded_to_tile_w().0 >> TILE_W_SHIFT)
    }

    pub const fn tile_count_y(self) -> TileCount {
        TileCount(self.padded_to_tile_h().0 >> TILE_H_SHIFT)
    }
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stride(pub u16);

impl Stride {
    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

/// Ссылка на входной BGRA8-кадр с произвольным шагом строки (`stride`).
#[derive(Debug, Clone, Copy)]
pub struct FrameRef<'a> {
    pub data: &'a [u8],
    pub stride: Stride,
}

impl<'a> FrameRef<'a> {
    #[inline]
    pub const fn new(data: &'a [u8], stride: Stride) -> Self {
        Self { data, stride }
    }

    /// Плотный кадр без выравнивания строк (`stride = width * 4`).
    #[inline]
    pub const fn dense(data: &'a [u8], width: u16) -> Self {
        Self {
            data,
            stride: Stride(width * 4),
        }
    }
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TileCount(pub u16);

impl TileCount {
    pub const fn as_u16(self) -> u16 {
        self.0
    }

    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TileX(u8);

impl TileX {
    pub const fn try_new(raw: u8) -> Option<Self> {
        if raw <= TILE_X_MAX {
            Some(Self(raw))
        } else {
            None
        }
    }

    pub const fn new_masked(raw: u8) -> Self {
        Self(raw & TILE_X_MAX)
    }

    pub const fn as_u8(self) -> u8 {
        self.0
    }

    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TileY(u8);

impl TileY {
    // Сейчас TILE_Y_MAX = u8::MAX; проверка остаётся на случай смены формата.
    #[allow(clippy::absurd_extreme_comparisons)]
    pub const fn try_new(raw: u8) -> Option<Self> {
        if raw <= TILE_Y_MAX {
            Some(Self(raw))
        } else {
            None
        }
    }

    pub const fn new_masked(raw: u8) -> Self {
        Self(raw)
    }

    pub const fn as_u8(self) -> u8 {
        self.0
    }

    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileCoord {
    pub x: TileX,
    pub y: TileY,
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameId(u16);

impl FrameId {
    pub const fn new_masked(raw: u16) -> Self {
        Self(raw & FRAME_ID_MASK)
    }

    pub const fn next(self) -> Self {
        Self((self.0 + 1) & FRAME_ID_MASK)
    }

    pub const fn as_u16(self) -> u16 {
        self.0
    }
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkerCount(pub u8);

impl WorkerCount {
    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TileIndex(pub u16);

impl TileIndex {
    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SlotIdx(pub u8);

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ByteLen(pub u32);

impl ByteLen {
    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MediaEpoch(u8);

impl MediaEpoch {
    pub const fn new_masked(raw: u8) -> Self {
        Self(raw & MEDIA_EPOCH_MASK)
    }

    pub const fn next(self) -> Self {
        Self((self.0 + 1) & MEDIA_EPOCH_MASK)
    }

    pub const fn as_u8(self) -> u8 {
        self.0
    }

    /// Новее ли `self`, чем `other`, с учётом переполнения: вперёд не более половины круга.
    pub const fn is_newer_than(self, other: Self) -> bool {
        let ahead = self.0.wrapping_sub(other.0) & MEDIA_EPOCH_MASK;
        ahead != 0 && ahead <= MEDIA_EPOCH_MASK / 2
    }
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Permille(u16);

impl Permille {
    pub const fn try_new(raw: u16) -> Option<Self> {
        if raw <= PERMILLE_MAX {
            Some(Self(raw))
        } else {
            None
        }
    }

    pub const fn new_clamped(raw: u16) -> Self {
        if raw > PERMILLE_MAX {
            Self(PERMILLE_MAX)
        } else {
            Self(raw)
        }
    }

    pub const fn as_u16(self) -> u16 {
        self.0
    }
}

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Millis(pub u32);

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Micros(pub u64);

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BitrateKbps(pub u32);

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MaxDatagramSize(pub u16);

#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FramesPerSec(pub u8);

/// Доля от 0 до 1. Внутри хранится в тысячных (0..=1000), чтобы не было
/// NaN/отрицательных/выхода за диапазон. 1000 = 1.0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ratio(u16);

impl Ratio {
    pub const ZERO: Self = Self(0);
    pub const FULL: Self = Self(1000);

    /// Из долей 0.0..=1.0. NaN → 0, выход за диапазон → кламп.
    pub const fn from_f32(v: f32) -> Self {
        if v.is_nan() || v <= 0.0 {
            Self::ZERO
        } else if v >= 1.0 {
            Self::FULL
        } else {
            // (v * 1000.0) as u16 — усечение, не округление
            let p = (v * 1000.0) as u16;
            if p > 1000 { Self::FULL } else { Self(p) }
        }
    }

    /// Из процентов 0..=100.
    pub const fn from_percent(p: u8) -> Self {
        Self::from_permille(p as u16 * 10)
    }

    /// Из тысячных 0..=1000; выход за диапазон насыщается.
    pub const fn from_permille(v: u16) -> Self {
        if v > 1000 { Self::FULL } else { Self(v) }
    }

    pub const fn permille(self) -> u16 {
        self.0
    }

    pub const fn as_f32(self) -> f32 {
        self.0 as f32 / 1000.0
    }

    /// Доля от `total`, округлённая вниз, но не больше `total`.
    pub const fn of(self, total: usize) -> usize {
        let share = self.0 as usize;
        total / 1000 * share + total % 1000 * share / 1000
    }

    /// Доля от бюджета с учётом `quota: Option<usize>` и уже потраченного.
    pub fn budget(self, quota: Option<usize>, remaining: usize) -> usize {
        let Some(q) = quota else { return remaining };
        self.of(q).min(remaining)
    }
}
