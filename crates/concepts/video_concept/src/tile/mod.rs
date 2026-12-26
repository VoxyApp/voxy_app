pub mod batch;
pub mod codec;
pub mod diff;
pub mod rects;
pub mod session;
pub mod ycocg;

use lz4_flex::block::CompressTable;

use crate::consts::{
    MAX_TILES_4K, TILE_CHROMA_PIXELS, TILE_COMPRESSED_SCRATCH_BYTES, TILE_MASK_WORDS_4K,
    TILE_PIXELS, TILE_RAW_444_BYTES, TILE_X_MAX, TILE_Y_MAX,
};
use crate::format::TileSubheader;
use crate::types::{Pixels, TileCoord, TileCount, TileIndex, TileX, TileY};

/// Сетка тайлов 32x16 для конкретного разрешения кадра (до 4096x4096 px, до 16384 тайлов).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileGrid {
    pub padded_width: Pixels,
    pub padded_height: Pixels,
    pub tiles_x: TileCount,
    pub tiles_y: TileCount,
    pub total_tiles: TileCount,
}

impl TileGrid {
    pub const fn from_dimensions(width: Pixels, height: Pixels) -> Option<Self> {
        if width.as_u16() == 0 || height.as_u16() == 0 {
            return None;
        }
        let padded_width = width.padded_to_tile_w();
        let padded_height = height.padded_to_tile_h();
        let tiles_x = padded_width.tile_count_x();
        let tiles_y = padded_height.tile_count_y();

        if tiles_x.as_usize() > (TILE_X_MAX as usize + 1)
            || tiles_y.as_usize() > (TILE_Y_MAX as usize + 1)
        {
            return None;
        }

        let Some(total) = tiles_x.as_usize().checked_mul(tiles_y.as_usize()) else {
            return None;
        };
        if total == 0 || total > MAX_TILES_4K {
            return None;
        }

        Some(Self {
            padded_width,
            padded_height,
            tiles_x,
            tiles_y,
            total_tiles: TileCount(total as u16),
        })
    }

    #[inline(always)]
    pub const fn coord_to_index(self, coord: TileCoord) -> Option<TileIndex> {
        if (coord.x.as_u8() as u16) >= self.tiles_x.as_u16()
            || (coord.y.as_u8() as u16) >= self.tiles_y.as_u16()
        {
            return None;
        }
        let idx = coord.y.as_u8() as u16 * self.tiles_x.as_u16() + coord.x.as_u8() as u16;
        Some(TileIndex(idx))
    }

    #[inline(always)]
    pub const fn index_to_coord(self, idx: TileIndex) -> Option<TileCoord> {
        if idx.0 >= self.total_tiles.as_u16() {
            return None;
        }
        let tx = self.tiles_x.as_u16();
        let x = TileX::new_masked((idx.0 % tx) as u8);
        let y = TileY::new_masked((idx.0 / tx) as u8);
        Some(TileCoord { x, y })
    }
}

/// Битовая маска изменённых тайлов до 4K (256 * 8 = 2048 байт на стеке, 0 аллокаций).
#[derive(Debug, Clone)]
pub struct TileDirtyMask {
    pub bits: [u64; TILE_MASK_WORDS_4K],
    dirty_count: TileCount,
}

impl Default for TileDirtyMask {
    fn default() -> Self {
        Self::new()
    }
}

impl TileDirtyMask {
    pub const fn new() -> Self {
        Self {
            bits: [0u64; TILE_MASK_WORDS_4K],
            dirty_count: TileCount(0),
        }
    }

    #[inline]
    pub fn mutate_bits(&mut self, f: impl FnOnce(&mut [u64; TILE_MASK_WORDS_4K])) {
        f(&mut self.bits);
        let mut count = 0u32;
        for word in self.bits {
            count += word.count_ones();
        }
        self.dirty_count = TileCount(count as u16);
    }

    #[inline(always)]
    pub const fn clear_bit(&mut self, idx: TileIndex) {
        let i = idx.as_usize();
        debug_assert!(i < MAX_TILES_4K);
        let word = i >> 6;
        let bit = 1u64 << (i & 63);
        if (self.bits[word] & bit) != 0 {
            self.bits[word] &= !bit;
            self.dirty_count.0 -= 1;
        }
    }

    #[inline]
    pub fn union_with(&mut self, other: &TileDirtyMask) {
        let mut count = 0u32;
        for i in 0..TILE_MASK_WORDS_4K {
            self.bits[i] |= other.bits[i];
            count += self.bits[i].count_ones();
        }
        self.dirty_count = TileCount(count as u16);
    }

    #[inline(always)]
    pub fn clear(&mut self) {
        self.bits = [0u64; TILE_MASK_WORDS_4K];
        self.dirty_count = TileCount(0);
    }

    #[inline(always)]
    pub const fn set(&mut self, idx: TileIndex) {
        let i = idx.as_usize();
        debug_assert!(i < MAX_TILES_4K);
        let word = i >> 6;
        let bit = 1u64 << (i & 63);
        if (self.bits[word] & bit) == 0 {
            self.bits[word] |= bit;
            self.dirty_count.0 += 1;
        }
    }

    #[inline(always)]
    pub const fn is_set(&self, idx: TileIndex) -> bool {
        let i = idx.as_usize();
        if i >= MAX_TILES_4K {
            return false;
        }
        (self.bits[i >> 6] & (1u64 << (i & 63))) != 0
    }

    #[inline(always)]
    pub const fn dirty_count(&self) -> TileCount {
        self.dirty_count
    }

    #[inline(always)]
    pub const fn is_empty(&self) -> bool {
        self.dirty_count.0 == 0
    }

    #[inline]
    pub fn iter_dirty(&self) -> DirtyTileIter<'_> {
        DirtyTileIter {
            words: &self.bits,
            word_idx: 0,
            current: self.bits[0],
        }
    }
}

pub struct DirtyTileIter<'a> {
    words: &'a [u64; TILE_MASK_WORDS_4K],
    word_idx: usize,
    current: u64,
}

impl Iterator for DirtyTileIter<'_> {
    type Item = TileIndex;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        while self.current == 0 {
            self.word_idx += 1;
            if self.word_idx >= TILE_MASK_WORDS_4K {
                return None;
            }
            self.current = self.words[self.word_idx];
        }
        let tz = self.current.trailing_zeros() as usize;
        self.current &= self.current - 1;
        Some(TileIndex(((self.word_idx << 6) + tz) as u16))
    }
}

/// Переиспользуемый scratch-буфер воркера (4.25 КБ буферы + 8 КБ LZ4-таблица, 0 аллокаций в hot path).
pub struct TileScratch {
    /// Планарный буфер тайла 32x16:
    /// - 4:4:4: [0..512]=Y, [512..1024]=Co, [1024..1536]=Cg
    /// - 4:2:0: [0..512]=Y, [512..640]=Co_420, [640..768]=Cg_420
    pub raw_pack: [u8; TILE_RAW_444_BYTES],
    /// Выход закодированного тайла (LZ4 или Raw420).
    pub compressed: [u8; TILE_COMPRESSED_SCRATCH_BYTES],
    /// Переиспользуемая хэш-таблица LZ4 (16-битная, подходит для входов < 65535 Б).
    pub lz4_table: CompressTable,
}

impl Default for TileScratch {
    fn default() -> Self {
        Self::new()
    }
}

impl TileScratch {
    pub fn new() -> Self {
        Self {
            raw_pack: [0u8; TILE_RAW_444_BYTES],
            compressed: [0u8; TILE_COMPRESSED_SCRATCH_BYTES],
            lz4_table: CompressTable::small(),
        }
    }

    pub fn new_boxed() -> Box<Self> {
        Box::new(Self::new())
    }

    #[inline(always)]
    pub fn planes_444_mut(&mut self) -> (&mut [u8], &mut [u8], &mut [u8]) {
        let (y, rest) = self.raw_pack.split_at_mut(TILE_PIXELS);
        let (co, cg) = rest.split_at_mut(TILE_PIXELS);
        (y, co, cg)
    }

    #[inline(always)]
    pub fn planes_444(&self) -> (&[u8], &[u8], &[u8]) {
        let (y, rest) = self.raw_pack.split_at(TILE_PIXELS);
        let (co, cg) = rest.split_at(TILE_PIXELS);
        (y, co, cg)
    }

    #[inline(always)]
    pub fn planes_420(&self) -> (&[u8], &[u8], &[u8]) {
        let (y, rest) = self.raw_pack.split_at(TILE_PIXELS);
        let (co, rest2) = rest.split_at(TILE_CHROMA_PIXELS);
        let cg = &rest2[..TILE_CHROMA_PIXELS];
        (y, co, cg)
    }
}

/// Конечный курсор Rolling Intra-Refresh с Idle Silence:
/// после последнего изменения экрана проходит ровно 1 полный цикл по сетке
/// и останавливается (0 пакетов/с, чтобы Wi-Fi/5G модем ушёл в энергосбережение).
#[derive(Debug, Default, Clone, Copy)]
pub struct RirCursor {
    next_tile: TileIndex,
    remaining_tiles: TileCount,
}

impl RirCursor {
    pub const fn new() -> Self {
        Self {
            next_tile: TileIndex(0),
            remaining_tiles: TileCount(0),
        }
    }

    /// Вызывается при появлении любого грязного тайла или смене эпохи/разрешения.
    #[inline(always)]
    pub fn on_activity(&mut self, grid: TileGrid) {
        self.remaining_tiles = grid.total_tiles;
    }

    #[inline(always)]
    pub const fn is_idle(self) -> bool {
        self.remaining_tiles.as_u16() == 0
    }

    /// Помечает до `budget` тайлов для RIR. Если `idle_silence == true` и цикл завершён,
    /// ничего не помечает и возвращает `TileCount(0)`.
    pub fn mark_batch(
        &mut self,
        grid: TileGrid,
        budget: TileCount,
        idle_silence: bool,
        mask: &mut TileDirtyMask,
    ) -> TileCount {
        let total = grid.total_tiles.as_u16();
        if total == 0 {
            return TileCount(0);
        }

        let count = if idle_silence {
            let to_run = budget
                .as_u16()
                .min(self.remaining_tiles.as_u16())
                .min(total);
            self.remaining_tiles.0 -= to_run;
            to_run
        } else {
            budget.as_u16().min(total)
        };

        if count == 0 {
            return TileCount(0);
        }

        let mut cursor = self.next_tile.0 % total;
        for _ in 0..count {
            mask.set(TileIndex(cursor));
            cursor += 1;
            if cursor >= total {
                cursor = 0;
            }
        }
        self.next_tile = TileIndex(cursor);
        TileCount(count)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodedTile {
    pub subheader: TileSubheader,
    pub payload_len: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileEncodeError {
    /// max_payload меньше 448 Б (не помещается даже Packed420).
    MtuTooSmall { required: usize, limit: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileDecodeError {
    OutOfBounds(TileCoord),
    EpochMismatch { expected: u8, actual: u8 },
    InvalidLz4,
    UnexpectedSize { expected: usize, actual: usize },
}
