use std::time::{Duration, Instant};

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

#[derive(Debug, Clone, Copy)]
pub struct EncodeOptions {
    pub dt: Millis,
    pub hw_available: bool,
    pub force_420: bool,
    pub enable_rir: bool,
    pub enable_copy_rect: bool,
    pub force_keyframe: bool,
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
        self.copy_seq = 0;
        self.rir = RirCursor::new();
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

        let is_keyframe = opts.force_keyframe || !self.has_prev;
        if is_keyframe {
            self.adaptive = AdaptiveController::new(VideoCodecId::VoxyTile, self.adaptive.epoch);
            self.copy_seq = 0;
        }

        // Режим H264Hw: VoxyTile не запускается, считаем только diff.
        if !is_keyframe && opts.hw_available && self.adaptive.active_codec == VideoCodecId::H264Hw {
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
            let switched_to = self.adaptive.evaluate(
                self.grid.total_tiles,
                stats,
                opts.dt,
                cfg.power_profile,
                true,
            );

            std::mem::swap(&mut self.prev_padded, &mut self.curr_padded);
            return Ok(FrameReport {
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
            });
        }

        let mut diff_time = Duration::ZERO;
        let mut diff_dirty: u16;
        let mut moves = MoveList::default();
        let rir_step: u16;

        if is_keyframe {
            self.mask.clear();
            for i in 0..self.grid.total_tiles.as_u16() {
                self.mask.set(TileIndex(i));
            }
            self.rir = RirCursor::new();
            self.rir.on_activity(self.grid);
            diff_dirty = self.grid.total_tiles.as_u16();
            rir_step = 0;
        } else {
            let t_diff = Instant::now();
            diff_bgra_frames(
                &self.prev_padded,
                &self.curr_padded,
                self.dst_stride,
                self.grid,
                &mut self.mask,
            );
            diff_dirty = self.mask.dirty_count().as_u16();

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
            diff_time = t_diff.elapsed();

            if diff_dirty > 0 || !moves.as_slice().is_empty() {
                self.rir.on_activity(self.grid);
            }

            if opts.enable_rir {
                let budget = TileCount(self.grid.total_tiles.as_u16().div_ceil(cfg.rir_divisor));
                rir_step = self
                    .rir
                    .mark_batch(
                        self.grid,
                        budget,
                        cfg.power_profile.rir_idle_silence(),
                        &mut self.mask,
                    )
                    .as_u16();
            } else {
                rir_step = 0;
            }
        }

        self.frame_id = self.frame_id.next();
        let frame_id = self.frame_id;
        let epoch = self.adaptive.epoch;

        let mut moves_record = [0u8; MOVES_MAX_BYTES];
        let moves_len = if !moves.as_slice().is_empty() {
            self.copy_seq = self.copy_seq.wrapping_add(1);
            encode_moves(self.copy_seq, frame_id.as_u16(), &moves, &mut moves_record)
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
        let planned_dirty = self.mask.dirty_count();

        let mut stats = FrameEncodeStats::new();
        let mut payload_bytes = 0usize;
        let mut enc_time = Duration::ZERO;
        let mut early_abort: Option<EarlyAbortReason> = None;

        // Префикс [moves_len][moves_bytes...] пишется в начало каждой датаграммы кадра.
        self.datagram_buf[0] = moves_len as u8;
        if moves_len > 0 {
            self.datagram_buf[1..1 + moves_len].copy_from_slice(&moves_record[..moves_len]);
        }

        let mut batch = TileBatchWriter::new(&mut self.datagram_buf[header_prefix_len..dgram_cap]);

        for idx in self.mask.iter_dirty() {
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
            self.tile_modes[idx.as_usize()] = enc.subheader.mode;
            payload_bytes += enc.payload_len;
            on_tile_size(enc.payload_len);

            let payload = &self.enc_scratch.compressed[..enc.payload_len];
            if !batch.try_push(enc.subheader, payload) {
                let batch_len = batch.len();
                drop(batch);
                stats.datagram_count = stats.datagram_count.saturating_add(1);
                stats.wire_bytes = stats
                    .wire_bytes
                    .saturating_add((DATAGRAM_HEADER_BYTES + header_prefix_len + batch_len) as u32);
                on_datagram(&self.datagram_buf[..header_prefix_len + batch_len]);

                batch = TileBatchWriter::new(&mut self.datagram_buf[header_prefix_len..dgram_cap]);
                let pushed = batch.try_push(enc.subheader, payload);
                debug_assert!(pushed);
            }

            if let Some(reason) = self.adaptive.check_early_abort(
                planned_dirty,
                stats,
                cfg.power_profile,
                opts.hw_available,
            ) {
                early_abort = Some(reason);
                break;
            }
        }

        if let Some(reason) = early_abort {
            self.adaptive.abort_to_hw();
            std::mem::swap(&mut self.prev_padded, &mut self.curr_padded);
            self.has_prev = true;
            return Ok(FrameReport {
                is_keyframe,
                frame_id,
                epoch: self.adaptive.epoch,
                diff_dirty,
                rir_step,
                rir_idle: self.rir.is_idle(),
                copy_moves: moves.as_slice().len(),
                payload_bytes,
                stats,
                active_codec: self.adaptive.active_codec,
                switched_to: Some(VideoCodecId::H264Hw),
                early_abort: Some(reason),
                hw_bypassed: false,
                diff_time,
                enc_time,
            });
        }

        let batch_len = batch.len();
        drop(batch);
        if batch_len > 0 || moves_len > 0 {
            stats.datagram_count = stats.datagram_count.saturating_add(1);
            stats.wire_bytes = stats
                .wire_bytes
                .saturating_add((DATAGRAM_HEADER_BYTES + header_prefix_len + batch_len) as u32);
            on_datagram(&self.datagram_buf[..header_prefix_len + batch_len]);
        }

        let switched_to = self.adaptive.evaluate(
            self.grid.total_tiles,
            stats,
            opts.dt,
            cfg.power_profile,
            opts.hw_available,
        );

        std::mem::swap(&mut self.prev_padded, &mut self.curr_padded);
        self.has_prev = true;

        Ok(FrameReport {
            is_keyframe,
            frame_id,
            epoch,
            diff_dirty,
            rir_step,
            rir_idle: self.rir.is_idle(),
            copy_moves: moves.as_slice().len(),
            payload_bytes,
            stats,
            active_codec: self.adaptive.active_codec,
            switched_to,
            early_abort: None,
            hw_bypassed: false,
            diff_time,
            enc_time,
        })
    }
}

pub struct TileDecoderSession {
    dec_scratch: Box<TileScratch>,
    copy_rx: CopySequence,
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
        }
    }

    pub fn reset_epoch(&mut self, shadow: &mut TileShadowBuffer, epoch: MediaEpoch) {
        shadow.reset_epoch(epoch);
        self.copy_rx = CopySequence::new();
    }

    /// Декодирует одну датаграмму сессии `[moves_len][moves?][tile_batch]` в `shadow`.
    pub fn decode_datagram(
        &mut self,
        datagram: &[u8],
        shadow: &mut TileShadowBuffer,
    ) -> Result<usize, SessionDecodeError> {
        let (&moves_len_u8, rest) = datagram
            .split_first()
            .ok_or(SessionDecodeError::EmptyDatagram)?;
        let moves_len = usize::from(moves_len_u8);
        let (moves_bytes, batch_bytes) = rest
            .split_at_checked(moves_len)
            .ok_or(SessionDecodeError::InvalidMovesRecord)?;

        if moves_len > 0 {
            let (seq, _frame_id, moves, used) =
                decode_moves(moves_bytes).ok_or(SessionDecodeError::InvalidMovesRecord)?;
            if used != moves_len {
                return Err(SessionDecodeError::InvalidMovesRecord);
            }
            match self.copy_rx.accept(seq) {
                CopyAction::Apply => {
                    shadow
                        .apply_moves(moves.as_slice())
                        .ok_or(SessionDecodeError::MovesOutOfBounds)?;
                }
                CopyAction::Ignore => {}
                CopyAction::Resync => return Err(SessionDecodeError::MovesResyncRequired),
            }
        }

        let mut decoded_tiles = 0usize;
        for item in TileBatchIter::new(batch_bytes) {
            let (sub, payload) = item.map_err(SessionDecodeError::Batch)?;
            VoxyTileDecoder::decode_tile(sub, payload, shadow, &mut self.dec_scratch)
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

    /// Простой детерминированный симулятор сети: потери, дубликаты и перестановки.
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
        };
        enc.encode_frame(&f0, &cfg, opts, |d| ch.send(d), |_| {})
            .unwrap();
        for pkt in ch.drain() {
            dec.decode_datagram(&pkt, &mut shadow).unwrap();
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
            dec.decode_datagram(&pkt, &mut shadow).unwrap();
        }
    }
}
