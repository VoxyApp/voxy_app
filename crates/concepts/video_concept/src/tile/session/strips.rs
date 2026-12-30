use lib_protocol::bytes::BytesMut;

use crate::consts::{TILE_H, TILE_W};
use crate::scroll::MoveRect;
use crate::strip::{
    STRIP_HEADER_BYTES, STRIP_MAX_W, StripEncoder, StripRect, StripScale, next_hint_w,
};
use crate::tile::diff::changed_rows;
use crate::tile::{TileDirtyMask, TileGrid};
use crate::types::TileIndex;

use super::encoder::TileEncoderSession;
use super::plan::SendPlan;
#[cfg(not(target_arch = "wasm32"))]
use super::pool;

/// Изменившиеся строки тайла, если их выгоднее послать полосой, чем целым тайлом.
#[allow(clippy::too_many_arguments)]
pub(super) fn tile_strip_rows(
    grid: TileGrid,
    height: usize,
    stride: usize,
    prev_padded: &[u8],
    curr_padded: &[u8],
    moves: &[MoveRect],
    idx: TileIndex,
) -> Option<(usize, usize)> {
    let tiles_x = grid.tiles_x.as_usize();
    let (tx, ty) = (idx.as_usize() % tiles_x, idx.as_usize() / tiles_x);
    let (r0, r1) = changed_rows(
        prev_padded,
        curr_padded,
        stride,
        grid.padded_width.as_usize(),
        moves,
        tx,
        ty,
    )?;
    // Невидимое выравнивание не считаем; полная высота уходит обычным тайлом.
    let visible = height.saturating_sub(ty * TILE_H);
    let (r0, r1) = (r0, r1.min(visible));
    (r0 < r1 && r1 - r0 < TILE_H).then_some((r0, r1))
}

pub(super) struct StripCtx<'a> {
    pub grid: TileGrid,
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub prev_padded: &'a [u8],
    pub curr_padded: &'a [u8],
    pub motion_y_bits: u8,
    pub plan: &'a SendPlan,
    pub strip_mask: &'a TileDirtyMask,
    pub scale: StripScale,
    pub heavy: &'a TileDirtyMask,
}

impl StripCtx<'_> {
    fn strip_rows(&self, idx: TileIndex) -> Option<(usize, usize)> {
        tile_strip_rows(
            self.grid,
            self.height,
            self.stride,
            self.prev_padded,
            self.curr_padded,
            self.plan.moves.as_slice(),
            idx,
        )
    }

    fn rows_for(&self, idx: TileIndex) -> Option<(usize, usize)> {
        if !self.strip_mask.is_set(idx) {
            return None;
        }
        let rows = (!self.plan.moves.as_slice().is_empty()
            && !self.plan.older_pending.is_set(idx)
            && self.plan.diff_mask.is_set(idx))
        .then(|| self.strip_rows(idx))
        .flatten();
        Some(rows.unwrap_or((0, TILE_H)))
    }

    pub(super) fn encode_row<F: FnMut(&[u8], &[u8])>(
        &self,
        ty: usize,
        enc: &mut StripEncoder,
        hint_w: &mut usize,
        mut push: F,
    ) -> usize {
        let tiles_x = self.grid.tiles_x.as_usize();
        let max_len = usize::from(u16::MAX);
        let mut payload_total = 0;
        let mut hdr = [0u8; STRIP_HEADER_BYTES];

        let mut tx = 0;
        while tx < tiles_x {
            let idx = |tx: usize| TileIndex((ty * tiles_x + tx) as u16);
            let Some((r0, r1)) = self.rows_for(idx(tx)) else {
                tx += 1;
                continue;
            };
            let heavy = self.heavy.is_set(idx(tx));
            // Текст в полном качестве, пока кадр не перегружен целиком.
            let (bits, scale) = if heavy || self.scale == StripScale::Half {
                (self.motion_y_bits, self.scale)
            } else {
                (8, StripScale::Full)
            };
            let mut end = tx + 1;
            while end < tiles_x
                && self.heavy.is_set(idx(end)) == heavy
                && self.rows_for(idx(end)) == Some((r0, r1))
            {
                end += 1;
            }
            let mut x = tx * TILE_W;
            let right = if (r0, r1) == (0, TILE_H) {
                end * TILE_W
            } else {
                (end * TILE_W).min(self.width)
            };
            while x < right {
                let rect = StripRect {
                    x,
                    y: ty * TILE_H + r0,
                    w: right - x,
                    h: r1 - r0,
                    half: false,
                };
                let Some((chunk, data)) = enc.encode_chunk(
                    self.curr_padded,
                    self.stride,
                    rect,
                    max_len,
                    bits,
                    scale,
                    *hint_w,
                ) else {
                    break;
                };
                *hint_w = next_hint_w(chunk.w, data.len(), max_len);
                chunk.write_header(data.len(), &mut hdr);
                push(&hdr, data);
                payload_total += data.len();
                x += chunk.w;
            }
            tx = end;
        }
        payload_total
    }
}

impl TileEncoderSession {
    /// Дописывает полосы в конец `out` и возвращает суммарный размер сжатых данных.
    pub(super) fn write_strips(
        &mut self,
        plan: &SendPlan,
        strip_mask: &TileDirtyMask,
        scale: StripScale,
        out: &mut BytesMut,
    ) -> usize {
        let ctx = StripCtx {
            grid: self.screen.grid,
            width: usize::from(self.screen.width),
            height: usize::from(self.screen.height),
            stride: self.screen.dst_stride.as_usize(),
            prev_padded: &self.screen.prev_padded,
            curr_padded: &self.screen.curr_padded,
            motion_y_bits: self.motion_y_bits,
            plan,
            strip_mask,
            scale,
            heavy: &self.screen.heavy,
        };
        let tiles_y = self.screen.grid.tiles_y.as_usize();

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(pool) = self.strip_pool.as_mut() {
            let tiles_x = self.screen.grid.tiles_x.as_usize();
            let mut dirty_rows = [0usize; 256];
            let mut n_dirty = 0usize;
            for ty in 0..tiles_y.min(dirty_rows.len()) {
                if (0..tiles_x).any(|tx| strip_mask.is_set(TileIndex((ty * tiles_x + tx) as u16))) {
                    dirty_rows[n_dirty] = ty;
                    n_dirty += 1;
                }
            }
            if n_dirty >= pool::PARALLEL_STRIP_ROWS
                && let Some(total) = pool.run(&ctx, &dirty_rows[..n_dirty], out)
            {
                return total;
            }
        }

        let mut hint_w = STRIP_MAX_W;
        let mut payload_total = 0;
        for ty in 0..tiles_y {
            payload_total += ctx.encode_row(ty, &mut self.strip_enc, &mut hint_w, |hdr, data| {
                out.extend_from_slice(hdr);
                out.extend_from_slice(data);
            });
        }
        payload_total
    }
}
