use crate::consts::DATAGRAM_HEADER_BYTES;
use crate::control::{AdaptiveController, EarlyAbortReason, FrameEncodeStats, VideoEncoderConfig};
use crate::format::{TileMode, VideoCodecId};
use crate::scroll::{
    CopyAction, CopySequence, MOVES_MAX_BYTES, MoveList, ScrollDetector, apply_move, decode_moves,
    encode_moves,
};
use crate::shadow::TileShadowBuffer;
use crate::tile::batch::{TileBatchError, TileBatchIter, TileBatchWriter};
use crate::tile::codec::{VoxyTileDecoder, VoxyTileEncoder};
use crate::tile::diff::{copy_bgra_padded, diff_bgra_frames};
use crate::tile::{
    RirCursor, TileDecodeError, TileDirtyMask, TileEncodeError, TileGrid, TileScratch,
};
use crate::types::{FrameId, MediaEpoch, Millis, Pixels, Stride, TileCount, TileIndex};
use lib_utils::time::{Duration, Instant};

const HW_PROBE_INTERVAL_MS: u32 = 250;
const HW_PROBE_MAX_TILES: usize = 128;

#[derive(Debug, Clone, Copy)]
pub struct EncodeOptions {
    pub dt: Millis,
    pub hw_available: bool,
    pub force_420: bool,
    pub enable_rir: bool,
    pub enable_copy_rect: bool,
    pub force_keyframe: bool,

    /// Лимит wire-байт на один кадр (None = без ограничения).
    /// Непоместившиеся тайлы остаются в `pending` и уходят в следующих кадрах.
    pub max_frame_wire_bytes: Option<u32>,
}

struct SendPlan {
    diff_mask: TileDirtyMask,
    send_mask: TileDirtyMask,
    moves: MoveList,
    diff_dirty: u16,
    rir_step: u16,
    diff_time: Duration,
}

/// Расчёт бюджета одного кадра в байтах из целевого битрейта (kbps) и длительности кадра.
#[inline]
pub const fn wire_budget_for_dt(bitrate_kbps: u32, dt: Millis) -> u32 {
    // kbps * 1000 / 8 * dt_ms / 1000 = kbps * dt_ms / 8
    ((bitrate_kbps as u64 * dt.0 as u64) / 8) as u32
}

#[derive(Debug, Clone, Copy)]
pub struct FrameReport {
    pub is_keyframe: bool,
    pub frame_id: FrameId,
    pub epoch: MediaEpoch,
    pub diff_dirty: u16,
    pub rir_step: u16,
    pub rir_idle: bool,
    pub copy_moves: usize,
    pub payload_bytes: usize,
    pub stats: FrameEncodeStats,
    pub active_codec: VideoCodecId,
    pub switched_to: Option<VideoCodecId>,
    pub early_abort: Option<EarlyAbortReason>,
    pub hw_bypassed: bool,
    pub diff_time: Duration,
    pub enc_time: Duration,
    pub pending_remaining: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionDecodeError {
    EmptyDatagram,
    InvalidMovesRecord,
    MovesOutOfBounds,
    MovesResyncRequired,
    Batch(TileBatchError),
    Tile(TileDecodeError),
}

pub struct TileEncoderSession {
    width: u16,
    height: u16,
    grid: TileGrid,
    dst_stride: Stride,
    prev_padded: Vec<u8>,
    curr_padded: Vec<u8>,
    mask: TileDirtyMask,
    rir: RirCursor,
    scroll: ScrollDetector,
    copy_seq: u16,
    adaptive: AdaptiveController,
    enc_scratch: Box<TileScratch>,
    datagram_buf: Vec<u8>,
    tile_modes: Vec<TileMode>,
    frame_id: FrameId,
    has_prev: bool,
    need_full_frame: bool,
    hw_probe_accum_ms: u32,
    pending: TileDirtyMask,
}

impl TileEncoderSession {
    pub fn new(
        width: u16,
        height: u16,
        epoch: MediaEpoch,
        cfg: &VideoEncoderConfig,
    ) -> Option<Self> {
        let grid = TileGrid::from_dimensions(Pixels(width), Pixels(height))?;
        let dst_stride = Stride(grid.padded_width.as_u16().checked_mul(4)?);
        let padded_len = grid
            .padded_height
            .as_usize()
            .checked_mul(dst_stride.as_usize())?;
        let total = grid.total_tiles.as_usize();

        Some(Self {
            width,
            height,
            grid,
            dst_stride,
            prev_padded: vec![0u8; padded_len],
            curr_padded: vec![0u8; padded_len],
            mask: TileDirtyMask::new(),
            rir: RirCursor::new(),
            scroll: ScrollDetector::default(),
            copy_seq: 0,
            adaptive: AdaptiveController::new(VideoCodecId::VoxyTile, epoch),
            enc_scratch: TileScratch::new_boxed(),
            datagram_buf: vec![0u8; cfg.max_datagram_payload().max(MOVES_MAX_BYTES + 1)],
            tile_modes: vec![TileMode::Sub444; total],
            frame_id: FrameId::new_masked(0),
            has_prev: false,
            need_full_frame: true,
            hw_probe_accum_ms: 0,
            pending: TileDirtyMask::new(),
        })
    }

    pub const fn width(&self) -> u16 {
        self.width
    }

    pub const fn height(&self) -> u16 {
        self.height
    }

    pub const fn grid(&self) -> TileGrid {
        self.grid
    }

    pub const fn dst_stride(&self) -> Stride {
        self.dst_stride
    }

    pub const fn epoch(&self) -> MediaEpoch {
        self.adaptive.epoch
    }

    pub const fn active_codec(&self) -> VideoCodecId {
        self.adaptive.active_codec
    }

    pub fn tile_modes(&self) -> &[TileMode] {
        &self.tile_modes
    }

    pub fn matches_resolution(&self, width: u16, height: u16) -> bool {
        self.width == width && self.height == height
    }

    pub fn reset_stream(&mut self, epoch: MediaEpoch) {
        self.adaptive = AdaptiveController::new(VideoCodecId::VoxyTile, epoch);
        self.has_prev = false;
        self.need_full_frame = true;
        self.hw_probe_accum_ms = 0;
        self.copy_seq = 0;
        self.rir = RirCursor::new();
        self.pending.clear();
    }

    /// Помещает запрошенные приёмником тайлы в очередь отправки (`pending`).
    pub fn request_retransmit(&mut self, tiles: &[TileIndex]) {
        let total = self.grid.total_tiles.as_u16();
        for &idx in tiles {
            if idx.0 < total {
                self.pending.set(idx);
            }
        }
    }

    pub const fn pending_count(&self) -> u16 {
        self.pending.dirty_count().as_u16()
    }

    /// Кодирует один BGRA-кадр. Готовые датаграммы передаются в `on_datagram` без аллокаций.
    /// `on_tile_size` (опционально) получает размер payload каждого закодированного тайла.
    pub fn encode_frame<F, S>(
        &mut self,
        bgra: &[u8],
        cfg: &VideoEncoderConfig,
        opts: EncodeOptions,
        mut on_datagram: F,
        mut on_tile_size: S,
    ) -> Result<FrameReport, TileEncodeError>
    where
        F: FnMut(&[u8]),
        S: FnMut(usize),
    {
        copy_bgra_padded(
            bgra,
            Pixels(self.width),
            Pixels(self.height),
            Stride(self.width * 4),
            &mut self.curr_padded,
            self.dst_stride,
            self.grid,
        );

        if !opts.force_keyframe
            && self.has_prev
            && opts.hw_available
            && self.adaptive.active_codec == VideoCodecId::H264Hw
        {
            return Ok(self.encode_hw_bypass(cfg, opts));
        }

        let is_keyframe = opts.force_keyframe || !self.has_prev || self.need_full_frame;
        if opts.force_keyframe {
            self.adaptive.active_codec = VideoCodecId::VoxyTile;
            self.adaptive.epoch = self.adaptive.epoch.next();
        }
        if is_keyframe {
            self.need_full_frame = false;
            self.copy_seq = 0;
        }

        let plan = self.prepare_send_plan(cfg, opts, is_keyframe);

        self.frame_id = self.frame_id.next();
        let frame_id = self.frame_id;
        let epoch = self.adaptive.epoch;

        let mut moves_record = [0u8; MOVES_MAX_BYTES];
        let moves_len = if !plan.moves.as_slice().is_empty() {
            self.copy_seq = self.copy_seq.wrapping_add(1);
            encode_moves(
                self.copy_seq,
                frame_id.as_u16(),
                &plan.moves,
                &mut moves_record,
            )
        } else {
            0
        };

        let header_prefix_len = 1 + moves_len;
        let dgram_cap = cfg.max_datagram_payload();
        if self.datagram_buf.len() < dgram_cap {
            self.datagram_buf.resize(dgram_cap, 0);
        }
        let max_tile_payload = cfg
            .max_tile_payload()
            .min(dgram_cap.saturating_sub(header_prefix_len + 6));
        let prefer_packed = cfg.power_profile.prefer_packed_over_raw();
        let planned_diff_dirty = TileCount(plan.diff_dirty);

        let mut stats = FrameEncodeStats::new();
        let mut diff_stats = FrameEncodeStats::new();
        let mut payload_bytes = 0usize;
        let mut enc_time = Duration::ZERO;
        let mut early_abort: Option<EarlyAbortReason> = None;

        // Префикс [moves_len][moves_bytes...] пишется в начало каждой датаграммы кадра.
        self.datagram_buf[0] = moves_len as u8;
        if moves_len > 0 {
            self.datagram_buf[1..1 + moves_len].copy_from_slice(&moves_record[..moves_len]);
        }

        let mut batch = TileBatchWriter::new(&mut self.datagram_buf[header_prefix_len..dgram_cap]);

        for idx in plan.send_mask.iter_dirty() {
            let Some(coord) = self.grid.index_to_coord(idx) else {
                continue;
            };
            let t_enc = Instant::now();
            let enc = VoxyTileEncoder::encode_tile(
                &self.curr_padded,
                self.dst_stride,
                self.grid,
                coord,
                frame_id,
                epoch,
                max_tile_payload,
                opts.force_420,
                prefer_packed,
                &mut self.enc_scratch,
            )?;
            enc_time += t_enc.elapsed();

            stats.record_tile(enc.subheader.mode);
            if plan.diff_mask.is_set(idx) {
                diff_stats.record_tile(enc.subheader.mode);
            }
            self.tile_modes[idx.as_usize()] = enc.subheader.mode;
            payload_bytes += enc.payload_len;
            on_tile_size(enc.payload_len);

            let payload = &self.enc_scratch.compressed[..enc.payload_len];
            if !batch.try_push(enc.subheader, payload) {
                let batch_len = batch.len();
                drop(batch);
                let dgram_wire = (DATAGRAM_HEADER_BYTES + header_prefix_len + batch_len) as u32;
                stats.datagram_count = stats.datagram_count.saturating_add(1);
                stats.wire_bytes = stats.wire_bytes.saturating_add(dgram_wire);
                if plan.diff_dirty > 0 {
                    diff_stats.wire_bytes = stats.wire_bytes;
                }
                on_datagram(&self.datagram_buf[..header_prefix_len + batch_len]);

                batch = TileBatchWriter::new(&mut self.datagram_buf[header_prefix_len..dgram_cap]);
                let pushed = batch.try_push(enc.subheader, payload);
                debug_assert!(pushed);
            }
            self.pending.clear_bit(idx);

            if let Some(reason) = self.adaptive.check_early_abort(
                planned_diff_dirty,
                diff_stats,
                cfg.power_profile,
                opts.hw_available,
            ) {
                early_abort = Some(reason);
                break;
            }

            if let Some(limit) = opts.max_frame_wire_bytes {
                let projected = stats.wire_bytes.saturating_add(
                    (DATAGRAM_HEADER_BYTES + header_prefix_len + batch.len()) as u32,
                );
                if projected >= limit {
                    break;
                }
            }
        }

        if let Some(reason) = early_abort {
            self.adaptive.abort_to_hw();
            self.need_full_frame = true;
            self.pending.clear();
            std::mem::swap(&mut self.prev_padded, &mut self.curr_padded);
            self.has_prev = true;
            return Ok(FrameReport {
                is_keyframe,
                frame_id,
                epoch: self.adaptive.epoch,
                diff_dirty: plan.diff_dirty,
                rir_step: plan.rir_step,
                rir_idle: self.rir.is_idle(),
                copy_moves: plan.moves.as_slice().len(),
                payload_bytes,
                stats,
                active_codec: self.adaptive.active_codec,
                switched_to: Some(VideoCodecId::H264Hw),
                early_abort: Some(reason),
                hw_bypassed: false,
                diff_time: plan.diff_time,
                enc_time,
                pending_remaining: 0,
            });
        }

        let batch_len = batch.len();
        drop(batch);
        if batch_len > 0 || moves_len > 0 {
            let dgram_wire = (DATAGRAM_HEADER_BYTES + header_prefix_len + batch_len) as u32;
            stats.datagram_count = stats.datagram_count.saturating_add(1);
            stats.wire_bytes = stats.wire_bytes.saturating_add(dgram_wire);
            if plan.diff_dirty > 0 {
                diff_stats.wire_bytes = stats.wire_bytes;
            }
            on_datagram(&self.datagram_buf[..header_prefix_len + batch_len]);
        }

        let eval_dt = if is_keyframe { Millis(0) } else { opts.dt };
        let switched_to = self.adaptive.evaluate(
            self.grid.total_tiles,
            diff_stats,
            eval_dt,
            cfg.power_profile,
            opts.hw_available,
        );
        if switched_to == Some(VideoCodecId::H264Hw) {
            self.need_full_frame = true;
            self.pending.clear();
        }

        std::mem::swap(&mut self.prev_padded, &mut self.curr_padded);
        self.has_prev = true;

        Ok(FrameReport {
            is_keyframe,
            frame_id,
            epoch,
            diff_dirty: plan.diff_dirty,
            rir_step: plan.rir_step,
            rir_idle: self.rir.is_idle(),
            copy_moves: plan.moves.as_slice().len(),
            payload_bytes,
            stats,
            active_codec: self.adaptive.active_codec,
            switched_to,
            early_abort: None,
            hw_bypassed: false,
            diff_time: plan.diff_time,
            enc_time,
            pending_remaining: self.pending.dirty_count().as_u16(),
        })
    }

    /// Режим H264Hw: VoxyTile не отправляется, считаем diff и периодически пробуем энтропию.
    fn encode_hw_bypass(&mut self, cfg: &VideoEncoderConfig, opts: EncodeOptions) -> FrameReport {
        let t_diff = Instant::now();
        diff_bgra_frames(
            &self.prev_padded,
            &self.curr_padded,
            self.dst_stride,
            self.grid,
            &mut self.mask,
        );
        let diff_time = t_diff.elapsed();
        let diff_dirty = self.mask.dirty_count();

        let mut stats = FrameEncodeStats::new();
        stats.dirty_tiles = diff_dirty;

        self.hw_probe_accum_ms = self.hw_probe_accum_ms.saturating_add(opts.dt.0);
        if self.hw_probe_accum_ms >= HW_PROBE_INTERVAL_MS && diff_dirty.as_u16() > 0 {
            self.hw_probe_accum_ms = 0;
            let max_tile_payload = cfg.max_tile_payload();
            let prefer_packed = cfg.power_profile.prefer_packed_over_raw();
            let mut probe_stats = FrameEncodeStats::new();
            for idx in self.mask.iter_dirty().take(HW_PROBE_MAX_TILES) {
                let Some(coord) = self.grid.index_to_coord(idx) else {
                    continue;
                };
                if let Ok(enc) = VoxyTileEncoder::encode_tile(
                    &self.curr_padded,
                    self.dst_stride,
                    self.grid,
                    coord,
                    self.frame_id,
                    self.adaptive.epoch,
                    max_tile_payload,
                    opts.force_420,
                    prefer_packed,
                    &mut self.enc_scratch,
                ) {
                    probe_stats.record_tile(enc.subheader.mode);
                }
            }
            stats.sub444_tiles = probe_stats.sub444_tiles;
            stats.sub420_tiles = probe_stats.sub420_tiles;
            stats.packed420_tiles = probe_stats.packed420_tiles;
            stats.raw420_tiles = probe_stats.raw420_tiles;
            stats.dirty_tiles = probe_stats.dirty_tiles;
        }

        let switched_to = self.adaptive.evaluate(
            self.grid.total_tiles,
            stats,
            opts.dt,
            cfg.power_profile,
            true,
        );
        if switched_to == Some(VideoCodecId::VoxyTile) {
            self.need_full_frame = true;
        }

        std::mem::swap(&mut self.prev_padded, &mut self.curr_padded);
        FrameReport {
            is_keyframe: false,
            frame_id: self.frame_id,
            epoch: self.adaptive.epoch,
            diff_dirty: diff_dirty.as_u16(),
            rir_step: 0,
            rir_idle: self.rir.is_idle(),
            copy_moves: 0,
            payload_bytes: 0,
            stats,
            active_codec: self.adaptive.active_codec,
            switched_to,
            early_abort: None,
            hw_bypassed: true,
            diff_time,
            enc_time: Duration::ZERO,
            pending_remaining: 0,
        }
    }

    /// Вычисляет diff/scroll, обновляет очередь `pending` и при необходимости добавляет RIR.
    fn prepare_send_plan(
        &mut self,
        cfg: &VideoEncoderConfig,
        opts: EncodeOptions,
        is_keyframe: bool,
    ) -> SendPlan {
        if is_keyframe {
            self.pending.clear();
            for i in 0..self.grid.total_tiles.as_u16() {
                self.pending.set(TileIndex(i));
            }
            self.rir = RirCursor::new();
            self.rir.on_activity(self.grid);
            let diff_mask = self.pending.clone();
            let send_mask = self.pending.clone();
            return SendPlan {
                diff_mask,
                send_mask,
                moves: MoveList::default(),
                diff_dirty: self.grid.total_tiles.as_u16(),
                rir_step: 0,
                diff_time: Duration::ZERO,
            };
        }

        let t_diff = Instant::now();
        diff_bgra_frames(
            &self.prev_padded,
            &self.curr_padded,
            self.dst_stride,
            self.grid,
            &mut self.mask,
        );
        let mut diff_dirty = self.mask.dirty_count().as_u16();
        let mut moves = MoveList::default();

        let total = usize::from(self.grid.total_tiles.as_u16());
        if opts.enable_copy_rect && usize::from(diff_dirty) * 5 > total {
            let stride = self.dst_stride.as_usize();
            moves = self.scroll.detect(
                &self.prev_padded,
                &self.curr_padded,
                stride,
                usize::from(self.width),
                usize::from(self.height),
            );
            if !moves.as_slice().is_empty() {
                for &m in moves.as_slice() {
                    let _ = apply_move(&mut self.prev_padded, stride, 4, m);
                }
                // Если в `self.pending` оставались неотправленные тайлы, переносим их вместе со скроллом.
                let tiles_x = self.grid.tiles_x.as_usize();
                self.pending.mutate_bits(|bits| {
                    for &m in moves.as_slice() {
                        crate::scroll::propagate_pending(m, tiles_x, bits);
                    }
                });

                diff_bgra_frames(
                    &self.prev_padded,
                    &self.curr_padded,
                    self.dst_stride,
                    self.grid,
                    &mut self.mask,
                );
                diff_dirty = self.mask.dirty_count().as_u16();
            }
        }
        let diff_time = t_diff.elapsed();

        let diff_mask = self.mask.clone();
        self.pending.union_with(&diff_mask);

        if diff_dirty > 0 || !moves.as_slice().is_empty() {
            self.rir.on_activity(self.grid);
        }

        let mut send_mask = self.pending.clone();
        let rir_step = if opts.enable_rir
            && (self.pending.is_empty() || opts.max_frame_wire_bytes.is_none())
        {
            let budget = TileCount(self.grid.total_tiles.as_u16().div_ceil(cfg.rir_divisor));
            self.rir
                .mark_batch(
                    self.grid,
                    budget,
                    cfg.power_profile.rir_idle_silence(),
                    &mut send_mask,
                )
                .as_u16()
        } else {
            0
        };

        SendPlan {
            diff_mask,
            send_mask,
            moves,
            diff_dirty,
            rir_step,
            diff_time,
        }
    }
}

pub struct TileDecoderSession {
    dec_scratch: Box<TileScratch>,
    copy_rx: CopySequence,
    started_at: Instant,
}

impl Default for TileDecoderSession {
    fn default() -> Self {
        Self::new()
    }
}

impl TileDecoderSession {
    pub fn new() -> Self {
        Self {
            dec_scratch: TileScratch::new_boxed(),
            copy_rx: CopySequence::new(),
            started_at: Instant::now(),
        }
    }

    pub fn reset_epoch(&mut self, shadow: &mut TileShadowBuffer, epoch: MediaEpoch) {
        shadow.reset_epoch(epoch);
        self.copy_rx = CopySequence::new();
    }

    /// Декодирует одну датаграмму сессии `[moves_len][moves?][tile_batch]` в `shadow`
    /// с монотонным временем от старта сессии (совместимо с `wasm32`).
    pub fn decode_datagram(
        &mut self,
        datagram: &[u8],
        shadow: &mut TileShadowBuffer,
    ) -> Result<usize, SessionDecodeError> {
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        self.decode_datagram_at(datagram, shadow, now_ms)
    }

    /// Детерминированный вариант с явным `now_ms` (для тестов и ручного контроля времени).
    pub fn decode_datagram_at(
        &mut self,
        datagram: &[u8],
        shadow: &mut TileShadowBuffer,
        now_ms: u64,
    ) -> Result<usize, SessionDecodeError> {
        let (&moves_len_u8, rest) = datagram
            .split_first()
            .ok_or(SessionDecodeError::EmptyDatagram)?;
        let moves_len = usize::from(moves_len_u8);
        let (moves_bytes, batch_bytes) = rest
            .split_at_checked(moves_len)
            .ok_or(SessionDecodeError::InvalidMovesRecord)?;

        // Если в батче пришёл тайл новой эпохи, сбрасываем shadow до применения moves.
        if let Some(Ok((first_sub, _))) = TileBatchIter::new(batch_bytes).next() {
            if first_sub.epoch != shadow.active_epoch() {
                self.reset_epoch(shadow, first_sub.epoch);
            }
        }

        if moves_len > 0 {
            let (seq, frame_id_raw, moves, used) =
                decode_moves(moves_bytes).ok_or(SessionDecodeError::InvalidMovesRecord)?;
            if used != moves_len {
                return Err(SessionDecodeError::InvalidMovesRecord);
            }
            match self.copy_rx.accept(seq) {
                CopyAction::Apply => {
                    shadow
                        .apply_moves(moves.as_slice(), FrameId::new_masked(frame_id_raw), now_ms)
                        .ok_or(SessionDecodeError::MovesOutOfBounds)?;
                }
                CopyAction::Ignore => {}
                CopyAction::Resync => return Err(SessionDecodeError::MovesResyncRequired),
            }
        }

        let mut decoded_tiles = 0usize;
        for item in TileBatchIter::new(batch_bytes) {
            let (sub, payload) = item.map_err(SessionDecodeError::Batch)?;
            VoxyTileDecoder::decode_tile(sub, payload, shadow, &mut self.dec_scratch, now_ms)
                .map_err(SessionDecodeError::Tile)?;
            decoded_tiles += 1;
        }
        Ok(decoded_tiles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::PowerProfile;
    use crate::shadow::TILE_STALE_TIMEOUT_MS;

    struct SimChannel {
        rng: u64,
        loss_pct: u8,
        dup_pct: u8,
        reorder: bool,
        queue: Vec<Vec<u8>>,
    }

    impl SimChannel {
        fn new(seed: u64, loss_pct: u8, dup_pct: u8, reorder: bool) -> Self {
            Self {
                rng: seed | 1,
                loss_pct,
                dup_pct,
                reorder,
                queue: Vec::new(),
            }
        }

        fn next_u64(&mut self) -> u64 {
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 7;
            self.rng ^= self.rng << 17;
            self.rng
        }

        fn send(&mut self, datagram: &[u8]) {
            if (self.next_u64() % 100) < u64::from(self.loss_pct) {
                return;
            }
            self.queue.push(datagram.to_vec());
            if (self.next_u64() % 100) < u64::from(self.dup_pct) {
                self.queue.push(datagram.to_vec());
            }
        }

        fn drain(&mut self) -> Vec<Vec<u8>> {
            let mut out = std::mem::take(&mut self.queue);
            if self.reorder && out.len() > 1 {
                for i in (1..out.len()).rev() {
                    let j = (self.next_u64() as usize) % (i + 1);
                    out.swap(i, j);
                }
            }
            out
        }
    }

    fn make_frame(w: usize, h: usize, scroll_px: usize) -> Vec<u8> {
        let mut bgra = vec![0u8; w * h * 4];
        for y in 0..h {
            let sy = (y + scroll_px) % h;
            let row_seed = (sy as u32).wrapping_mul(2654435761);
            for x in 0..w {
                let off = (y * w + x) * 4;
                let v = ((row_seed ^ (x as u32).wrapping_mul(37)) >> 24) as u8;
                bgra[off..off + 4].copy_from_slice(&[
                    v,
                    v.wrapping_add(40),
                    v.wrapping_add(80),
                    255,
                ]);
            }
        }
        bgra
    }

    fn make_solid_frame(w: usize, h: usize, bgr: [u8; 3]) -> Vec<u8> {
        let mut bgra = vec![0u8; w * h * 4];
        for px in bgra.chunks_exact_mut(4) {
            px[0] = bgr[0];
            px[1] = bgr[1];
            px[2] = bgr[2];
            px[3] = 255;
        }
        bgra
    }

    #[test]
    fn roundtrip_scroll_over_reordered_channel() {
        let (w, h) = (640u16, 480u16);
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let epoch = MediaEpoch::new_masked(1);
        let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();
        let mut ch = SimChannel::new(42, 0, 15, true);

        let f0 = make_frame(w as usize, h as usize, 0);
        let opts = EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: false,
            enable_copy_rect: true,
            force_keyframe: true,
            max_frame_wire_bytes: None,
        };
        enc.encode_frame(&f0, &cfg, opts, |d| ch.send(d), |_| {})
            .unwrap();
        for pkt in ch.drain() {
            dec.decode_datagram_at(&pkt, &mut shadow, 0).unwrap();
        }
        assert!(shadow.is_full_for_switch());

        let f1 = make_frame(w as usize, h as usize, 32);
        let rep = enc
            .encode_frame(
                &f1,
                &cfg,
                EncodeOptions {
                    force_keyframe: false,
                    ..opts
                },
                |d| ch.send(d),
                |_| {},
            )
            .unwrap();
        assert!(rep.copy_moves > 0);

        for pkt in ch.drain() {
            dec.decode_datagram_at(&pkt, &mut shadow, 16).unwrap();
        }
    }

    #[test]
    fn codec_switch_returns_with_full_frame() {
        let (w, h) = (320u16, 240u16);
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::MobileEco);
        let epoch = MediaEpoch::new_masked(1);
        let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();

        let frame_a = make_solid_frame(w as usize, h as usize, [40, 80, 120]);
        let frame_noise = make_frame(w as usize, h as usize, 7);
        let frame_b = make_solid_frame(w as usize, h as usize, [200, 150, 50]);

        let base_opts = EncodeOptions {
            dt: Millis(250),
            hw_available: true,
            force_420: false,
            enable_rir: false,
            enable_copy_rect: false,
            force_keyframe: false,
            max_frame_wire_bytes: None,
        };

        // 1. Экран A в VoxyTile
        enc.encode_frame(
            &frame_a,
            &cfg,
            base_opts,
            |d| {
                dec.decode_datagram_at(d, &mut shadow, 0).unwrap();
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(enc.active_codec(), VideoCodecId::VoxyTile);

        // 2. Шумный кадр -> уход в H264Hw
        enc.encode_frame(&frame_noise, &cfg, base_opts, |_| {}, |_| {})
            .unwrap();
        assert_eq!(enc.active_codec(), VideoCodecId::H264Hw);

        // 3. Экран меняется на B и замирает -> возврат в VoxyTile
        let mut returned = false;
        for step in 0..30 {
            let rep = enc
                .encode_frame(
                    &frame_b,
                    &cfg,
                    base_opts,
                    |d| {
                        dec.decode_datagram_at(d, &mut shadow, 1000 + step * 250)
                            .unwrap();
                    },
                    |_| {},
                )
                .unwrap();
            if rep.active_codec == VideoCodecId::VoxyTile && !rep.hw_bypassed {
                assert!(rep.is_keyframe);
                returned = true;
                break;
            }
        }
        assert!(returned);
        assert!(shadow.is_full_for_switch());

        let mut decoded =
            vec![0u8; enc.grid().padded_height.as_usize() * enc.dst_stride().as_usize()];
        shadow.to_bgra8(&mut decoded, enc.dst_stride().as_usize());
        assert!(decoded[0].abs_diff(frame_b[0]) <= 2);
        assert!(decoded[1].abs_diff(frame_b[1]) <= 2);
        assert!(decoded[2].abs_diff(frame_b[2]) <= 2);
    }

    #[test]
    fn frame_id_rejects_stale_and_handles_wrap() {
        let grid = TileGrid::from_dimensions(Pixels(64), Pixels(32)).unwrap();
        let mut shadow = TileShadowBuffer::new(grid, MediaEpoch::new_masked(1)).unwrap();
        let idx = TileIndex(0);

        // Кадр 6 пришёл раньше кадра 5 -> 5 отклоняется.
        assert!(shadow.should_accept_tile(idx, FrameId::new_masked(6), 100));
        shadow.mark_updated(idx, FrameId::new_masked(6), 100);
        assert!(!shadow.should_accept_tile(idx, FrameId::new_masked(5), 110));
        assert!(shadow.should_accept_tile(idx, FrameId::new_masked(6), 110)); // дубликат ок

        // Переход 2047 -> 0 (11 бит).
        shadow.mark_updated(idx, FrameId::new_masked(2047), 200);
        assert!(shadow.should_accept_tile(idx, FrameId::new_masked(0), 210));

        // Долгая тишина >= 8 с разрешает любой frame_id.
        assert!(shadow.should_accept_tile(
            idx,
            FrameId::new_masked(1500),
            200 + TILE_STALE_TIMEOUT_MS
        ));
    }

    #[test]
    fn rir_does_not_trigger_hw_switch() {
        let (w, h) = (320u16, 240u16);
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::MobileEco);
        let epoch = MediaEpoch::new_masked(1);
        let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();

        let noise = make_frame(w as usize, h as usize, 0);
        // Первый кадр без HW (загрузили картинку)
        enc.encode_frame(
            &noise,
            &cfg,
            EncodeOptions {
                dt: Millis(16),
                hw_available: false,
                force_420: false,
                enable_rir: true,
                enable_copy_rect: false,
                force_keyframe: true,
                max_frame_wire_bytes: None,
            },
            |_| {},
            |_| {},
        )
        .unwrap();

        // Статичный кадр с включённым RIR и hw_available = true не должен уводить в H264Hw.
        for _ in 0..10 {
            let rep = enc
                .encode_frame(
                    &noise,
                    &cfg,
                    EncodeOptions {
                        dt: Millis(16),
                        hw_available: true,
                        force_420: false,
                        enable_rir: true,
                        enable_copy_rect: false,
                        force_keyframe: false,
                        max_frame_wire_bytes: None,
                    },
                    |_| {},
                    |_| {},
                )
                .unwrap();
            assert_eq!(rep.active_codec, VideoCodecId::VoxyTile);
        }
    }

    #[test]
    fn pacing_spreads_keyframe_across_frames() {
        let (w, h) = (320u16, 240u16);
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let epoch = MediaEpoch::new_masked(1);
        let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();

        let frame = make_frame(w as usize, h as usize, 0);
        let opts = EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: false,
            enable_copy_rect: false,
            force_keyframe: false,
            max_frame_wire_bytes: Some(8 * 1024),
        };

        // Первый кадр (keyframe) должен упереться в бюджет и оставить хвост в pending.
        let rep0 = enc
            .encode_frame(
                &frame,
                &cfg,
                opts,
                |d| {
                    dec.decode_datagram_at(d, &mut shadow, 0).unwrap();
                },
                |_| {},
            )
            .unwrap();
        assert!(rep0.is_keyframe);
        assert!(rep0.pending_remaining > 0);
        assert!(rep0.stats.wire_bytes <= 10 * 1024);

        // За следующие кадры того же изображения pending должен полностью доехать.
        let mut drained = false;
        for step in 1..30u64 {
            let rep = enc
                .encode_frame(
                    &frame,
                    &cfg,
                    opts,
                    |d| {
                        dec.decode_datagram_at(d, &mut shadow, step * 16).unwrap();
                    },
                    |_| {},
                )
                .unwrap();
            if rep.pending_remaining == 0 {
                drained = true;
                break;
            }
        }
        assert!(drained);
        assert!(shadow.is_full_for_switch());
    }

    #[test]
    fn nack_recovers_lost_tiles() {
        let (w, h) = (320u16, 240u16);
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let epoch = MediaEpoch::new_masked(1);
        let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();
        let mut lossy = SimChannel::new(7, 25, 0, true);

        let frame = make_frame(w as usize, h as usize, 0);
        let opts = EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: false,
            enable_copy_rect: false,
            force_keyframe: true,
            max_frame_wire_bytes: None,
        };

        enc.encode_frame(&frame, &cfg, opts, |d| lossy.send(d), |_| {})
            .unwrap();
        for pkt in lossy.drain() {
            dec.decode_datagram_at(&pkt, &mut shadow, 0).unwrap();
        }
        assert!(!shadow.is_full_for_switch());

        // Собираем недостающие тайлы и запрашиваем точечный ретрансмит (NACK).
        let mut missing = vec![TileIndex(0); enc.grid().total_tiles.as_usize()];
        let n = shadow.collect_missing_tiles(&mut missing);
        assert!(n > 0);
        enc.request_retransmit(&missing[..n]);

        // Следующий кадр статичный и без RIR — уедут только запрошенные тайлы.
        enc.encode_frame(
            &frame,
            &cfg,
            EncodeOptions {
                force_keyframe: false,
                ..opts
            },
            |d| {
                dec.decode_datagram_at(d, &mut shadow, 16).unwrap();
            },
            |_| {},
        )
        .unwrap();
        assert!(shadow.is_full_for_switch());
    }
}
