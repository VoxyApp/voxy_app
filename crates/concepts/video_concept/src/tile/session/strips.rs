use crate::consts::{DATAGRAM_HEADER_BYTES, TILE_H, TILE_W};
use crate::control::FrameEncodeStats;
use crate::scroll::MoveRect;
use crate::strip::{
    STRIP_HEADER_BYTES, STRIP_MARKER, STRIP_MAX_W, StripEncoder, StripRect, StripScale, next_hint_w,
};
use crate::tile::diff::changed_rows;
use crate::tile::{TileDirtyMask, TileGrid};
use crate::types::{FrameId, TileIndex};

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
        if self.scale == StripScale::Full {
            return self.strip_rows(idx);
        }
        let rows = (!self.plan.moves.as_slice().is_empty()
            && !self.plan.older_pending.is_set(idx)
            && self.plan.diff_mask.is_set(idx))
        .then(|| self.strip_rows(idx))
        .flatten();
        Some(rows.unwrap_or((0, TILE_H)))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn encode_row<F: FnMut(&[u8])>(
        &self,
        ty: usize,
        prefix: usize,
        dgram_cap: usize,
        enc: &mut StripEncoder,
        dgram_buf: &mut [u8],
        at: &mut usize,
        hint_w: &mut usize,
        flush: &mut F,
    ) -> usize {
        let tiles_x = self.grid.tiles_x.as_usize();
        let max_len = dgram_cap.saturating_sub(prefix + STRIP_HEADER_BYTES);
        let mut payload_total = 0;

        let mut tx = 0;
        while tx < tiles_x {
            let idx = |tx: usize| TileIndex((ty * tiles_x + tx) as u16);
            let Some((r0, r1)) = self.rows_for(idx(tx)) else {
                tx += 1;
                continue;
            };
            let mut end = tx + 1;
            while end < tiles_x && self.rows_for(idx(end)) == Some((r0, r1)) {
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
                let room = dgram_cap.saturating_sub(*at + STRIP_HEADER_BYTES);
                let Some((chunk, data)) = enc.encode_chunk(
                    self.curr_padded,
                    self.stride,
                    rect,
                    max_len,
                    self.motion_y_bits,
                    self.scale,
                    *hint_w,
                ) else {
                    break;
                };
                *hint_w = next_hint_w(chunk.w, data.len(), max_len);
                if data.len() > room {
                    flush(&dgram_buf[..*at]);
                    *at = prefix;
                }
                let body = *at + STRIP_HEADER_BYTES;
                chunk.write_header(data.len(), &mut dgram_buf[*at..body]);
                dgram_buf[body..body + data.len()].copy_from_slice(data);
                *at = body + data.len();
                payload_total += data.len();
                x += chunk.w;
            }
            tx = end;
        }
        payload_total
    }
}

impl TileEncoderSession {
    /// Возвращает суммарный размер сжатых данных.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn send_strips<F: FnMut(&[u8])>(
        &mut self,
        plan: &SendPlan,
        strip_mask: &TileDirtyMask,
        scale: StripScale,
        moves_record: &[u8],
        frame_id: FrameId,
        dgram_cap: usize,
        stats: &mut FrameEncodeStats,
        on_datagram: &mut F,
    ) -> usize {
        let moves_len = moves_record.len();
        let prefix = 3 + moves_len + 2;
        let frame_at = 3 + moves_len;
        self.datagram_buf[1] = STRIP_MARKER;
        self.datagram_buf[2] = moves_len as u8;
        self.datagram_buf[3..frame_at].copy_from_slice(moves_record);
        self.datagram_buf[frame_at..prefix].copy_from_slice(&frame_id.as_u16().to_le_bytes());

        let ctx = StripCtx {
            grid: self.grid,
            width: usize::from(self.width),
            height: usize::from(self.height),
            stride: self.dst_stride.as_usize(),
            prev_padded: &self.prev_padded,
            curr_padded: &self.curr_padded,
            motion_y_bits: self.motion_y_bits,
            plan,
            strip_mask,
            scale,
        };
        let tiles_y = self.grid.tiles_y.as_usize();

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(pool) = self.strip_pool.as_mut() {
            let tiles_x = self.grid.tiles_x.as_usize();
            let mut dirty_rows = [0usize; 256];
            let mut n_dirty = 0usize;
            for ty in 0..tiles_y.min(dirty_rows.len()) {
                if (0..tiles_x).any(|tx| strip_mask.is_set(TileIndex((ty * tiles_x + tx) as u16))) {
                    dirty_rows[n_dirty] = ty;
                    n_dirty += 1;
                }
            }
            if n_dirty >= pool::PARALLEL_STRIP_ROWS {
                let header = &self.datagram_buf[..prefix];
                return pool.run(&ctx, &dirty_rows[..n_dirty], header, dgram_cap, |dgram| {
                    stats.datagram_count = stats.datagram_count.saturating_add(1);
                    stats.wire_bytes = stats
                        .wire_bytes
                        .saturating_add((DATAGRAM_HEADER_BYTES + dgram.len()) as u32);
                    on_datagram(dgram);
                });
            }
        }

        // Однопоточный путь (wasm32 и небольшие скролл-полосы), без аллокаций.
        let mut at = prefix;
        let mut hint_w = STRIP_MAX_W;
        let mut payload_total = 0;
        let mut flush = |buf: &[u8]| {
            stats.datagram_count = stats.datagram_count.saturating_add(1);
            stats.wire_bytes = stats
                .wire_bytes
                .saturating_add((DATAGRAM_HEADER_BYTES + buf.len()) as u32);
            on_datagram(buf);
        };

        for ty in 0..tiles_y {
            payload_total += ctx.encode_row(
                ty,
                prefix,
                dgram_cap,
                &mut self.strip_enc,
                &mut self.datagram_buf,
                &mut at,
                &mut hint_w,
                &mut flush,
            );
        }
        if at > prefix {
            flush(&self.datagram_buf[..at]);
        }
        payload_total
    }
}
