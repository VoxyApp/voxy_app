use crate::scroll::{MoveRect, apply_move};
use crate::strip::StripRect;
use std::cell::{Cell, UnsafeCell};
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::consts::{TILE_H, TILE_W};
use crate::format::{PixelFormat, VideoCodecId};
use crate::pool::VideoFrame;
use crate::tile::rects::{DirtyRectList, coalesce_dirty_rects};
use crate::tile::{TileDirtyMask, TileGrid};
use crate::types::{FrameId, MediaEpoch, TileCount, TileIndex};

pub const TILE_STALE_TIMEOUT_MS: u64 = 8_000;
const MAILBOX_SLOTS: usize = 3;
const IDX_MASK: u8 = 0b11;
const DIRTY_BIT: u8 = 0b100;

struct TripleBufferInner<T> {
    slots: [UnsafeCell<Option<T>>; MAILBOX_SLOTS],
    /// Биты 0..1: индекс среднего слота (0..=2); бит 2: есть непрочитанный кадр.
    shared: AtomicU8,
}

// SAFETY: write_idx эксклюзивно принадлежит Tx, read_idx — эксклюзивно Rx,
// а middle-слот недоступен никому, пока его индекс хранится в `shared`.
// Обмен слотами синхронизирован через swap(AcqRel).
unsafe impl<T: Send> Send for TripleBufferInner<T> {}
unsafe impl<T: Send> Sync for TripleBufferInner<T> {}

pub struct FrameMailboxTx<T> {
    inner: Arc<TripleBufferInner<T>>,
    write_idx: u8,
    _not_sync: PhantomData<Cell<()>>,
}

pub struct FrameMailboxRx<T> {
    inner: Arc<TripleBufferInner<T>>,
    read_idx: u8,
    _not_sync: PhantomData<Cell<()>>,
}

pub fn frame_mailbox<T>() -> (FrameMailboxTx<T>, FrameMailboxRx<T>) {
    let inner = Arc::new(TripleBufferInner {
        slots: [const { UnsafeCell::new(None) }; MAILBOX_SLOTS],
        shared: AtomicU8::new(1), // write = 0, middle = 1 (clean), read = 2
    });

    (
        FrameMailboxTx {
            inner: Arc::clone(&inner),
            write_idx: 0,
            _not_sync: PhantomData,
        },
        FrameMailboxRx {
            inner,
            read_idx: 2,
            _not_sync: PhantomData,
        },
    )
}

impl<T> FrameMailboxTx<T> {
    /// Публикует свежий кадр без блокировок (wait-free).
    /// Если UI не успел забрать предыдущий кадр — возвращает его для немедленного Drop.
    #[inline(always)]
    pub fn publish(&mut self, frame: T) -> Option<T> {
        // SAFETY: write_idx принадлежит исключительно Tx.
        let write_slot = unsafe { &mut *self.inner.slots[self.write_idx as usize].get() };
        let prev_in_write = write_slot.replace(frame);
        debug_assert!(prev_in_write.is_none());

        let prev = self
            .inner
            .shared
            .swap(DIRTY_BIT | self.write_idx, Ordering::AcqRel);
        self.write_idx = prev & IDX_MASK;

        // SAFETY: новый write_idx перешёл в эксклюзивное владение Tx.
        let reclaimed = unsafe { &mut *self.inner.slots[self.write_idx as usize].get() };
        reclaimed.take()
    }
}

impl<T> FrameMailboxRx<T> {
    /// Забирает последний кадр; если нового кадра нет — один Relaxed load без RMW.
    #[inline(always)]
    pub fn take_latest(&mut self) -> Option<T> {
        if (self.inner.shared.load(Ordering::Relaxed) & DIRTY_BIT) == 0 {
            return None;
        }

        let prev = self.inner.shared.swap(self.read_idx, Ordering::AcqRel);
        self.read_idx = prev & IDX_MASK;

        // SAFETY: новый read_idx перешёл в эксклюзивное владение Rx.
        let read_slot = unsafe { &mut *self.inner.slots[self.read_idx as usize].get() };
        read_slot.take()
    }
}

/// Теневой CPU-буфер YCoCg-R 4:4:4 для дедупликации тайлов и бесшовного перехода H264Hw -> VoxyTile.
pub struct TileShadowBuffer {
    pub grid: TileGrid,
    pub y_plane: Box<[u8]>,
    pub co_plane: Box<[u8]>,
    pub cg_plane: Box<[u8]>,
    /// Грязные тайлы, ожидающие загрузки на GPU через tex_sub_image_2d.
    pub dirty_mask: TileDirtyMask,
    /// Уникальные тайлы, полученные в текущей эпохе (для переключения H264Hw -> VoxyTile).
    filled_mask: TileDirtyMask,
    active_epoch: MediaEpoch,

    tile_frame_ids: Box<[u16]>,
    tile_updated_ms: Box<[u64]>,
}

impl TileShadowBuffer {
    pub fn new(grid: TileGrid, epoch: MediaEpoch) -> Option<Self> {
        let plane_len = grid
            .padded_width
            .as_usize()
            .checked_mul(grid.padded_height.as_usize())?;
        let _ = PixelFormat::YCoCgR444.padded_frame_bytes(grid.padded_width, grid.padded_height)?;

        let total = grid.total_tiles.as_usize();

        Some(Self {
            grid,
            y_plane: vec![0u8; plane_len].into_boxed_slice(),
            co_plane: vec![128u8; plane_len].into_boxed_slice(),
            cg_plane: vec![128u8; plane_len].into_boxed_slice(),
            dirty_mask: TileDirtyMask::new(),
            filled_mask: TileDirtyMask::new(),
            active_epoch: epoch,

            tile_frame_ids: vec![0u16; total].into_boxed_slice(),
            tile_updated_ms: vec![0u64; total].into_boxed_slice(),
        })
    }

    /// Записывает до `out.len()` индексов тайлов, ещё не полученных в текущей эпохе.
    pub fn collect_missing_tiles(&self, out: &mut [TileIndex]) -> usize {
        let total = self.grid.total_tiles.as_u16();
        let mut written = 0usize;
        for i in 0..total {
            if written >= out.len() {
                break;
            }
            let idx = TileIndex(i);
            if !self.filled_mask.is_set(idx) {
                out[written] = idx;
                written += 1;
            }
        }
        written
    }

    /// Принимает тайл, если он ещё не приходил в этой эпохе, либо `(new - last) & 0x07FF < 1024`
    /// (0 разрешает дубликат), либо тайл не обновлялся >= 8 с.
    #[inline]
    pub fn should_accept_tile(&self, idx: TileIndex, frame_id: FrameId, now_ms: u64) -> bool {
        let i = idx.as_usize();
        if i >= self.tile_frame_ids.len() {
            return false;
        }
        if !self.filled_mask.is_set(idx) {
            return true;
        }
        if now_ms.saturating_sub(self.tile_updated_ms[i]) >= TILE_STALE_TIMEOUT_MS {
            return true;
        }
        let diff = frame_id.as_u16().wrapping_sub(self.tile_frame_ids[i]) & 0x07FF;
        diff < 1024
    }

    #[inline(always)]
    pub const fn stride_bytes(&self) -> usize {
        self.grid.padded_width.as_usize()
    }

    #[inline(always)]
    pub fn mark_updated(&mut self, idx: TileIndex, frame_id: FrameId, now_ms: u64) {
        let i = idx.as_usize();
        self.dirty_mask.set(idx);
        self.filled_mask.set(idx);
        if i < self.tile_frame_ids.len() {
            self.tile_frame_ids[i] = frame_id.as_u16();
            self.tile_updated_ms[i] = now_ms;
        }
    }

    #[inline(always)]
    pub fn clear_dirty(&mut self) {
        self.dirty_mask.clear();
    }

    #[inline(always)]
    pub fn reset_epoch(&mut self, epoch: MediaEpoch) {
        self.active_epoch = epoch;
        self.dirty_mask.clear();
        self.filled_mask.clear();
        self.tile_frame_ids.fill(0);
        self.tile_updated_ms.fill(0);
    }

    #[inline(always)]
    pub const fn filled_tiles(&self) -> TileCount {
        self.filled_mask.dirty_count()
    }

    #[inline(always)]
    pub const fn active_epoch(&self) -> MediaEpoch {
        self.active_epoch
    }

    #[inline(always)]
    pub const fn is_full_for_switch(&self) -> bool {
        self.filled_tiles().as_u16() >= self.grid.total_tiles.as_u16()
    }

    /// Конвертирует весь теневой буфер в BGRA8 (для визуальной проверки в PoC / сохранения PNG).
    pub fn to_bgra8(&self, dst: &mut [u8], dst_stride: usize) {
        let w = self.grid.padded_width.as_usize();
        let h = self.grid.padded_height.as_usize();
        assert!(dst_stride >= w * 4);
        assert!(dst.len() >= h * dst_stride);

        for y in 0..h {
            let src_row = y * w;
            let dst_row = y * dst_stride;
            for x in 0..w {
                let (b, g, r) = crate::tile::ycocg::ycocg_to_bgr(
                    self.y_plane[src_row + x],
                    self.co_plane[src_row + x],
                    self.cg_plane[src_row + x],
                );
                let out = dst_row + x * 4;
                dst[out] = b;
                dst[out + 1] = g;
                dst[out + 2] = r;
                dst[out + 3] = 255;
            }
        }
    }

    /// Применяет сдвиги до тайлов того же кадра и помечает область для загрузки в GPU.
    /// `None`, если прямоугольник выходит за буфер (вход из сети недоверенный).
    pub fn apply_moves(
        &mut self,
        moves: &[MoveRect],
        frame_id: FrameId,
        now_ms: u64,
    ) -> Option<()> {
        let stride = self.stride_bytes();
        let tiles_x = self.grid.tiles_x.as_usize();
        let total = self.grid.total_tiles.as_u16();
        for &m in moves {
            for plane in [&mut self.y_plane, &mut self.co_plane, &mut self.cg_plane] {
                apply_move(plane, stride, 1, m)?;
            }
            if m.w == 0 || m.h == 0 {
                continue;
            }
            let (x, y) = (usize::from(m.x), usize::from(m.y));
            let (w, h) = (usize::from(m.w), usize::from(m.h));
            for ty in y / TILE_H..=(y + h - 1) / TILE_H {
                for tx in x / TILE_W..=(x + w - 1) / TILE_W {
                    let i = ty * tiles_x + tx;
                    if i < usize::from(total) {
                        self.dirty_mask.set(TileIndex(i as u16));
                        self.tile_frame_ids[i] = frame_id.as_u16();
                        self.tile_updated_ms[i] = now_ms;
                    }
                }
            }
        }
        Some(())
    }

    /// Записывает полосу (плоскости Y, Co, Cg подряд). Тайлы новее `frame_id` не трогает.
    pub fn blit_strip(
        &mut self,
        rect: StripRect,
        planes: &[u8],
        frame_id: FrameId,
        now_ms: u64,
    ) -> Option<()> {
        let stride = self.stride_bytes();
        let (ew, eh) = rect.encoded_dims();
        let area = ew * eh;
        if planes.len() != area * 3
            || rect.x + rect.w > stride
            || (rect.y + rect.h) * stride > self.y_plane.len()
        {
            return None;
        }
        let tiles_x = self.grid.tiles_x.as_usize();
        for ty in rect.y / TILE_H..=(rect.y + rect.h - 1) / TILE_H {
            for tx in rect.x / TILE_W..=(rect.x + rect.w - 1) / TILE_W {
                let i = ty * tiles_x + tx;
                let idx = TileIndex(i as u16);
                if !self.should_accept_tile(idx, frame_id, now_ms) {
                    continue;
                }
                let x0 = (tx * TILE_W).max(rect.x);
                let x1 = ((tx + 1) * TILE_W).min(rect.x + rect.w);
                let y0 = (ty * TILE_H).max(rect.y);
                let y1 = ((ty + 1) * TILE_H).min(rect.y + rect.h);

                if rect.half {
                    for y in y0..y1 {
                        let sy = (y - rect.y) >> 1;
                        let dst_row = y * stride;
                        for x in x0..x1 {
                            let from = sy * ew + ((x - rect.x) >> 1);
                            let to = dst_row + x;
                            self.y_plane[to] = planes[from];
                            self.co_plane[to] = planes[area + from];
                            self.cg_plane[to] = planes[2 * area + from];
                        }
                    }
                } else {
                    for y in y0..y1 {
                        let from = (y - rect.y) * rect.w + (x0 - rect.x);
                        let to = y * stride + x0;
                        let n = x1 - x0;
                        self.y_plane[to..to + n].copy_from_slice(&planes[from..from + n]);
                        self.co_plane[to..to + n].copy_from_slice(&planes[area + from..][..n]);
                        self.cg_plane[to..to + n].copy_from_slice(&planes[2 * area + from..][..n]);
                    }
                }
                self.dirty_mask.set(idx);
                // Заполненным считаем только тайл, покрытый полосой целиком.
                if (x0, x1, y0, y1)
                    == (
                        tx * TILE_W,
                        (tx + 1) * TILE_W,
                        ty * TILE_H,
                        (ty + 1) * TILE_H,
                    )
                {
                    self.filled_mask.set(idx);
                }
                self.tile_frame_ids[i] = frame_id.as_u16();
                self.tile_updated_ms[i] = now_ms;
            }
        }
        Some(())
    }

    /// Возвращает <= MAX_DIRTY_RECTS пиксельных прямоугольников для загрузки в GPU (0 аллокаций).
    #[inline]
    pub fn dirty_rects(&self) -> DirtyRectList {
        coalesce_dirty_rects(self.grid, &self.dirty_mask)
    }

    #[inline(always)]
    pub(crate) const fn tile_origin_offset(&self, tile_x: usize, tile_y: usize) -> usize {
        (tile_y * TILE_H) * self.stride_bytes() + tile_x * TILE_W
    }
}

/// Разделённый lock-free VideoMailbox (1 писатель -> 1 UI-читатель).
pub struct VideoMailboxTx {
    pub full_frame: FrameMailboxTx<VideoFrame>,
    active_codec: Arc<AtomicU8>,
}

pub struct VideoMailboxRx {
    pub full_frame: FrameMailboxRx<VideoFrame>,
    active_codec: Arc<AtomicU8>,
}

pub fn video_mailbox(initial_codec: VideoCodecId) -> (VideoMailboxTx, VideoMailboxRx) {
    let (tx, rx) = frame_mailbox();
    let active_codec = Arc::new(AtomicU8::new(initial_codec as u8));
    (
        VideoMailboxTx {
            full_frame: tx,
            active_codec: Arc::clone(&active_codec),
        },
        VideoMailboxRx {
            full_frame: rx,
            active_codec,
        },
    )
}

impl VideoMailboxTx {
    #[inline(always)]
    pub fn set_active_codec(&self, codec: VideoCodecId) {
        self.active_codec.store(codec as u8, Ordering::Release);
    }
}

impl VideoMailboxRx {
    #[inline(always)]
    pub fn active_codec(&self) -> Option<VideoCodecId> {
        VideoCodecId::from_u8(self.active_codec.load(Ordering::Acquire))
    }
}
