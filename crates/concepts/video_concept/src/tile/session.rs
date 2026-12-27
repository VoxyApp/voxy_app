use crate::consts::DATAGRAM_HEADER_BYTES;
use crate::consts::{TILE_H, TILE_W};
use crate::control::{AdaptiveController, EarlyAbortReason, FrameEncodeStats, VideoEncoderConfig};
use crate::format::{TileMode, VideoCodecId};
use crate::scroll::{
    CopyAction, CopySequence, MOVES_MAX_BYTES, MoveList, ScrollDetector, decode_moves, encode_moves,
};
use crate::shadow::TileShadowBuffer;
use crate::strip::{
    STRIP_HEADER_BYTES, STRIP_MARKER, STRIP_MAX_W, STRIP_RAW_MAX, StripEncoder, StripRect,
    StripScale, next_hint_w,
};
use crate::tile::batch::{TileBatchError, TileBatchIter, TileBatchWriter};
use crate::tile::codec::{VoxyTileDecoder, VoxyTileEncoder};
use crate::tile::diff::{changed_rows, copy_bgra_padded, diff_bgra_frames, diff_bgra_moved};
use crate::tile::{
    RirCursor, TileDecodeError, TileDirtyMask, TileEncodeError, TileGrid, TileScratch,
};
use crate::types::{FrameId, MediaEpoch, Millis, Pixels, Stride, TileCount, TileIndex};
use lib_utils::time::{Duration, Instant};

const HW_PROBE_INTERVAL_MS: u32 = 250;
const HW_PROBE_MAX_TILES: usize = 128;
/// Доля бюджета кадра, гарантированная досылке точной картинки.
const REPEAT_QUOTA_DIVISOR: usize = 4;
/// Кадр тяжелее стольких бюджетов: картинки шлём в половинном разрешении.
const HALF_PHOTOS_BUDGETS: usize = 2;
/// Тяжелее этого: в половинном разрешении идёт всё.
const HALF_ALL_BUDGETS: usize = 6;
/// Сколько раз повторить изменённый тайл и через какую паузу после отправки.
const REPEAT_COUNT: u8 = 1;
const REPEAT_DELAY_MS: u32 = 200;
/// Если текущей эпохи не видно так долго, принимаем любую (защита от переполнения 4 бит).
const EPOCH_TIMEOUT_MS: u64 = 2_000;

#[cfg(not(target_arch = "wasm32"))]
const PARALLEL_STRIP_ROWS: usize = 16;

#[cfg(not(target_arch = "wasm32"))]
struct StripWorker {
    enc: StripEncoder,
    dgram_buf: Vec<u8>,
    /// Упакованные датаграммы: подряд `[u16 len][bytes...]`.
    out: Vec<u8>,
}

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
    /// Отправляется после `send_mask`, на остаток бюджета.
    repeat_mask: TileDirtyMask,
    /// То, что ждало отправки до этого кадра: полосами это слать нельзя.
    older_pending: TileDirtyMask,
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
    /// Кадр не кодировался: канал ещё не отдал долг за прошлые. `prev` не менялся.
    pub skipped: bool,
}

struct StripCtx<'a> {
    grid: TileGrid,
    width: usize,
    height: usize,
    stride: usize,
    prev_padded: &'a [u8],
    curr_padded: &'a [u8],
    motion_y_bits: u8,
    plan: &'a SendPlan,
    strip_mask: &'a TileDirtyMask,
    scale: StripScale,
}

impl StripCtx<'_> {
    fn strip_rows(&self, idx: TileIndex) -> Option<(usize, usize)> {
        let tiles_x = self.grid.tiles_x.as_usize();
        let (tx, ty) = (idx.as_usize() % tiles_x, idx.as_usize() / tiles_x);
        let (r0, r1) = changed_rows(
            self.prev_padded,
            self.curr_padded,
            self.stride,
            self.grid.padded_width.as_usize(),
            self.plan.moves.as_slice(),
            tx,
            ty,
        )?;
        let visible = self.height.saturating_sub(ty * TILE_H);
        let (r0, r1) = (r0, r1.min(visible));
        (r0 < r1 && r1 - r0 < TILE_H).then_some((r0, r1))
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
    fn encode_row<F: FnMut(&[u8])>(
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionDecodeError {
    EmptyDatagram,
    InvalidMovesRecord,
    InvalidStrip,
    MovesOutOfBounds,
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
    repeats: Box<[u8]>,
    repeat_due_ms: Box<[u32]>,
    clock_ms: u32,
    /// Остаток бюджета в байтах; отрицательный = долг, кадры пропускаются.
    credit: i64,
    /// Был пропуск: последнее изменение ещё не отправлено.
    skipped_since_send: bool,
    strip_enc: StripEncoder,
    /// С какого тайла начинать повторы, чтобы низ кадра не голодал.
    repeat_cursor: u16,
    /// Бит яркости для "картинок" в движении; 8 = без потерь.
    motion_y_bits: u8,

    #[cfg(not(target_arch = "wasm32"))]
    strip_workers: Vec<StripWorker>,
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
            repeats: vec![0u8; total].into_boxed_slice(),
            repeat_due_ms: vec![0u32; total].into_boxed_slice(),
            clock_ms: 0,
            credit: 0,
            skipped_since_send: false,
            strip_enc: StripEncoder::default(),
            repeat_cursor: 0,
            motion_y_bits: 8,

            #[cfg(not(target_arch = "wasm32"))]
            strip_workers: Vec::new(),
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
        self.scroll.clear_hints();
        self.repeats.fill(0);
        self.credit = 0;
        self.skipped_since_send = false;
    }

    /// Качество фото-полос во время скролла: 8 = без потерь, 4..7 = грубее и дешевле.
    /// Точная картинка досылается повторами после остановки (нужен `enable_rir`).
    pub fn set_motion_quality(&mut self, y_bits: u8) {
        self.motion_y_bits = y_bits;
    }

    /// Тайлы из `TileDecoderSession::take_refresh`.
    pub fn request_retransmit_mask(&mut self, tiles: &TileDirtyMask) {
        self.pending.union_with(tiles);
    }

    /// Полный RIR-обход экрана: только при потерях у приёмника.
    pub fn request_full_refresh(&mut self) {
        self.rir.on_activity(self.grid);
    }

    /// Есть ли что отправлять, даже если кадр не меняется.
    pub fn has_backlog(&self) -> bool {
        self.skipped_since_send
            || !self.pending.is_empty()
            || !self.rir.is_idle()
            || self.repeats.iter().any(|&n| n > 0)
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
        self.clock_ms = self.clock_ms.saturating_add(opts.dt.0);
        // Кадр уходит целиком или не кодируется вовсе. Обрезанный кадр нельзя:
        // следующий сдвиг разнёс бы недосланные строки по экрану.
        if let Some(limit) = opts.max_frame_wire_bytes {
            let limit = i64::from(limit);
            self.credit = self.credit.saturating_add(limit).min(limit);
            let keyframe_due = opts.force_keyframe || !self.has_prev || self.need_full_frame;
            if self.credit <= 0 && !keyframe_due {
                self.skipped_since_send = true;
                return Ok(self.skipped_report());
            }
        }
        self.skipped_since_send = false;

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

        // [epoch][moves_len][moves?][tile_batch]
        let header_prefix_len = 2 + moves_len;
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
        self.datagram_buf[0] = epoch.as_u8();
        self.datagram_buf[1] = moves_len as u8;
        if moves_len > 0 {
            self.datagram_buf[2..2 + moves_len].copy_from_slice(&moves_record[..moves_len]);
        }

        let mut send_mask = plan.send_mask.clone();
        let mut strip_mask = TileDirtyMask::new();
        let scale = match opts.max_frame_wire_bytes {
            Some(limit) if opts.enable_rir && self.motion_y_bits < 8 => {
                self.choose_scale(&plan, limit as usize)
            }
            _ => StripScale::Full,
        };

        if scale != StripScale::Full {
            let due = self.clock_ms.saturating_add(REPEAT_DELAY_MS);
            for idx in send_mask.iter_dirty() {
                strip_mask.set(idx);
                self.pending.clear_bit(idx);
                // В том числе тайлы из pending: без повтора они остались бы мыльными.
                if let Some(left) = self.repeats.get_mut(idx.as_usize()) {
                    *left = REPEAT_COUNT;
                    self.repeat_due_ms[idx.as_usize()] = due;
                }
            }
            send_mask.clear();
        } else if !plan.moves.as_slice().is_empty() {
            for idx in plan.diff_mask.iter_dirty() {
                if !plan.older_pending.is_set(idx) && self.strip_rows(&plan, idx).is_some() {
                    strip_mask.set(idx);
                    send_mask.clear_bit(idx);
                    self.pending.clear_bit(idx);
                }
            }
        }

        let mut batch = TileBatchWriter::new(&mut self.datagram_buf[header_prefix_len..dgram_cap]);

        // Сначала обязательные тайлы, затем повторы. Из повторов первыми идут ещё ни разу
        // не уточнённые, по кругу: иначе верх чинится дважды раньше, чем низ хоть раз.
        // При скролле вверх (dy < 0) идём снизу вверх, чтобы в верхний тайл въезжали
        // уже уточнённые пиксели, а не мыльный шов.
        let scroll_up = plan.moves.as_slice().iter().any(|m| m.dy < 0);
        let mut first_pass = Vec::new();
        let mut second_pass = Vec::new();
        for idx in plan.repeat_mask.iter_dirty() {
            if self.repeats.get(idx.as_usize()) >= Some(&REPEAT_COUNT) {
                first_pass.push(idx);
            } else {
                second_pass.push(idx);
            }
        }
        if scroll_up {
            first_pass.reverse();
            second_pass.reverse();
        }

        let cursor = self.repeat_cursor;
        let split = |list: Vec<TileIndex>| {
            let pos = if scroll_up {
                list.partition_point(|i| i.0 > cursor)
            } else {
                list.partition_point(|i| i.0 < cursor)
            };
            let mut rotated = list;
            rotated.rotate_left(pos);
            rotated
        };
        let first_pass = split(first_pass);
        let second_pass = split(second_pass);

        let order = send_mask.iter_dirty().chain(first_pass).chain(second_pass);

        // Пока есть новое, повторам гарантирована доля бюджета; в покое им отдаётся весь.
        let idle = send_mask.is_empty() && strip_mask.is_empty();
        let repeat_quota = opts.max_frame_wire_bytes.map(|limit| {
            if idle {
                usize::try_from(self.credit).unwrap_or(0)
            } else {
                limit as usize / REPEAT_QUOTA_DIVISOR
            }
        });
        let mut repeat_spent = 0usize;
        for idx in order {
            let payload_before = payload_bytes;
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
            let is_repeat = plan.repeat_mask.is_set(idx);
            if let Some(left) = self.repeats.get_mut(idx.as_usize()) {
                if is_repeat {
                    *left = left.saturating_sub(1);
                }
                // Пауза отсчитывается от фактической отправки, а не от изменения.
                self.repeat_due_ms[idx.as_usize()] = self.clock_ms.saturating_add(REPEAT_DELAY_MS);
            }

            if let Some(reason) = self.adaptive.check_early_abort(
                planned_diff_dirty,
                diff_stats,
                cfg.power_profile,
                opts.hw_available,
            ) {
                early_abort = Some(reason);
                break;
            }

            // Квота не зависит от движения, поэтому досылка не голодает.
            if is_repeat {
                repeat_spent += payload_bytes - payload_before + 6;
                if repeat_quota.is_some_and(|quota| repeat_spent >= quota) {
                    self.repeat_cursor = if scroll_up {
                        if idx.0 == 0 {
                            self.grid.total_tiles.as_u16().saturating_sub(1)
                        } else {
                            idx.0 - 1
                        }
                    } else {
                        idx.0.saturating_add(1)
                    };
                    break;
                }
            }
        }

        if let Some(reason) = early_abort {
            self.adaptive.abort_to_hw();
            self.need_full_frame = true;
            self.pending.clear();
            self.repeats.fill(0);
            std::mem::swap(&mut self.prev_padded, &mut self.curr_padded);
            self.has_prev = true;
            return Ok(FrameReport {
                is_keyframe,
                frame_id,
                epoch: self.adaptive.epoch,
                diff_dirty: plan.diff_dirty,
                rir_step: plan.rir_step,
                rir_idle: !self.has_backlog(),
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
                skipped: false,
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

        // Полосы идут после тайловых датаграмм и тоже несут запись сдвигов.
        if !strip_mask.is_empty() {
            let t_enc = Instant::now();
            payload_bytes += self.send_strips(
                &plan,
                &strip_mask,
                scale,
                &moves_record[..moves_len],
                frame_id,
                dgram_cap,
                &mut stats,
                &mut on_datagram,
            );
            enc_time += t_enc.elapsed();
        }

        if opts.max_frame_wire_bytes.is_some() {
            self.credit = self.credit.saturating_sub(i64::from(stats.wire_bytes));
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
            self.repeats.fill(0);
        }

        std::mem::swap(&mut self.prev_padded, &mut self.curr_padded);
        self.has_prev = true;

        Ok(FrameReport {
            is_keyframe,
            frame_id,
            epoch,
            diff_dirty: plan.diff_dirty,
            rir_step: plan.rir_step,
            rir_idle: !self.has_backlog(),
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
            skipped: false,
        })
    }

    /// Режим H264Hw: VoxyTile не отправляется, считаем diff и периодически пробуем энтропию.
    /// Изменившиеся строки тайла, если их выгоднее послать полосой, чем целым тайлом.
    fn strip_rows(&self, plan: &SendPlan, idx: TileIndex) -> Option<(usize, usize)> {
        let tiles_x = self.grid.tiles_x.as_usize();
        let (tx, ty) = (idx.as_usize() % tiles_x, idx.as_usize() / tiles_x);
        let (r0, r1) = changed_rows(
            &self.prev_padded,
            &self.curr_padded,
            self.dst_stride.as_usize(),
            self.grid.padded_width.as_usize(),
            plan.moves.as_slice(),
            tx,
            ty,
        )?;
        // Невидимое выравнивание не считаем; полная высота уходит обычным тайлом.
        let visible = usize::from(self.height).saturating_sub(ty * TILE_H);
        let (r0, r1) = (r0, r1.min(visible));
        (r0 < r1 && r1 - r0 < TILE_H).then_some((r0, r1))
    }

    /// Возвращает суммарный размер сжатых данных.
    #[allow(clippy::too_many_arguments)]
    fn send_strips<F: FnMut(&[u8])>(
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
        {
            let tiles_x = self.grid.tiles_x.as_usize();
            let dirty_rows: Vec<usize> = (0..tiles_y)
                .filter(|&ty| {
                    (0..tiles_x).any(|tx| strip_mask.is_set(TileIndex((ty * tiles_x + tx) as u16)))
                })
                .collect();

            if dirty_rows.len() >= PARALLEL_STRIP_ROWS {
                let n_workers = lib_utils::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4)
                    .min(8)
                    .min(dirty_rows.len() / 4);

                if n_workers > 1 {
                    let header = &self.datagram_buf[..prefix];
                    while self.strip_workers.len() < n_workers {
                        self.strip_workers.push(StripWorker {
                            enc: StripEncoder::default(),
                            dgram_buf: vec![0u8; dgram_cap],
                            out: Vec::new(),
                        });
                    }
                    let chunk_rows = dirty_rows.len().div_ceil(n_workers);
                    let active = dirty_rows.chunks(chunk_rows).len();
                    let mut payload_total = 0usize;

                    lib_utils::thread::scope(|s| {
                        let mut handles = Vec::with_capacity(active);
                        for (worker, rows) in self
                            .strip_workers
                            .iter_mut()
                            .zip(dirty_rows.chunks(chunk_rows))
                        {
                            let ctx = &ctx;
                            handles.push(s.spawn(move || {
                                worker.out.clear();
                                if worker.dgram_buf.len() < dgram_cap {
                                    worker.dgram_buf.resize(dgram_cap, 0);
                                }
                                worker.dgram_buf[..prefix].copy_from_slice(header);
                                let mut at = prefix;
                                let mut hint_w = STRIP_MAX_W;
                                let mut local_payload = 0usize;
                                let mut push_dgram = |buf: &[u8]| {
                                    worker
                                        .out
                                        .extend_from_slice(&(buf.len() as u16).to_le_bytes());
                                    worker.out.extend_from_slice(buf);
                                };
                                for &ty in rows {
                                    local_payload += ctx.encode_row(
                                        ty,
                                        prefix,
                                        dgram_cap,
                                        &mut worker.enc,
                                        &mut worker.dgram_buf,
                                        &mut at,
                                        &mut hint_w,
                                        &mut push_dgram,
                                    );
                                }
                                if at > prefix {
                                    push_dgram(&worker.dgram_buf[..at]);
                                }
                                local_payload
                            }));
                        }
                        for h in handles {
                            payload_total += h.join().unwrap_or(0);
                        }
                    });

                    for worker in self.strip_workers.iter().take(active) {
                        let mut rest = worker.out.as_slice();
                        while let Some((len_bytes, tail)) = rest.split_first_chunk::<2>() {
                            let len = usize::from(u16::from_le_bytes(*len_bytes));
                            let (dgram, next) = tail.split_at(len);
                            stats.datagram_count = stats.datagram_count.saturating_add(1);
                            stats.wire_bytes = stats
                                .wire_bytes
                                .saturating_add((DATAGRAM_HEADER_BYTES + dgram.len()) as u32);
                            on_datagram(dgram);
                            rest = next;
                        }
                    }

                    return payload_total;
                }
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

    /// Насколько кадр тяжелее бюджета. Оценка по изменившимся строкам, около 1 байта на пиксель.
    fn choose_scale(&self, plan: &SendPlan, limit: usize) -> StripScale {
        let mut estimate = 0usize;
        for idx in plan.send_mask.iter_dirty() {
            let rows = (!plan.older_pending.is_set(idx) && plan.diff_mask.is_set(idx))
                .then(|| self.strip_rows(plan, idx))
                .flatten();
            let height = rows.map_or(TILE_H, |(r0, r1)| r1 - r0);
            estimate += height * TILE_W;
        }
        if estimate > limit.saturating_mul(HALF_ALL_BUDGETS) {
            StripScale::Half
        } else if estimate > limit.saturating_mul(HALF_PHOTOS_BUDGETS) {
            StripScale::HalfPhotos
        } else {
            StripScale::Full
        }
    }

    fn skipped_report(&self) -> FrameReport {
        FrameReport {
            is_keyframe: false,
            frame_id: FrameId::default(),
            epoch: self.adaptive.epoch,
            diff_dirty: 0,
            rir_step: 0,
            rir_idle: false,
            copy_moves: 0,
            payload_bytes: 0,
            stats: FrameEncodeStats::default(),
            active_codec: self.adaptive.active_codec,
            switched_to: None,
            early_abort: None,
            hw_bypassed: false,
            diff_time: Duration::ZERO,
            enc_time: Duration::ZERO,
            pending_remaining: self.pending_count(),
            skipped: true,
        }
    }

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
            skipped: false,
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
            self.repeats.fill(1);
            let diff_mask = self.pending.clone();
            let send_mask = self.pending.clone();
            return SendPlan {
                diff_mask,
                send_mask,
                repeat_mask: TileDirtyMask::new(),
                older_pending: TileDirtyMask::new(),
                moves: MoveList::default(),
                diff_dirty: self.grid.total_tiles.as_u16(),
                rir_step: 0,
                diff_time: Duration::ZERO,
            };
        }

        let t_diff = Instant::now();
        let stride = self.dst_stride.as_usize();
        let (width, height) = (usize::from(self.width), usize::from(self.height));
        let total = usize::from(self.grid.total_tiles.as_u16());
        let mut moves = MoveList::default();

        // Во время скролла первый diff не нужен: сразу проверяем прошлый dy.
        let hinted = opts.enable_copy_rect && self.scroll.has_hint();
        if hinted {
            moves = self
                .scroll
                .detect(&self.prev_padded, &self.curr_padded, stride, width, height);
        }
        if moves.as_slice().is_empty() {
            diff_bgra_frames(
                &self.prev_padded,
                &self.curr_padded,
                self.dst_stride,
                self.grid,
                &mut self.mask,
            );
            let dirty = usize::from(self.mask.dirty_count().as_u16());
            if opts.enable_copy_rect && !hinted && dirty * 5 > total {
                moves =
                    self.scroll
                        .detect(&self.prev_padded, &self.curr_padded, stride, width, height);
            }
        }
        if !moves.as_slice().is_empty() {
            // Неотправленные тайлы и таймеры повторов переезжают вместе со скроллом.
            let tiles_x = self.grid.tiles_x.as_usize();
            self.pending.mutate_bits(|bits| {
                for &m in moves.as_slice() {
                    crate::scroll::propagate_pending(m, tiles_x, bits);
                }
            });
            for &m in moves.as_slice() {
                crate::scroll::propagate_repeats(
                    m,
                    tiles_x,
                    &mut self.repeats,
                    &mut self.repeat_due_ms,
                );
            }
            // prev не сдвигаем: проверенные детектором строки просто пропускаются.
            diff_bgra_moved(
                &self.prev_padded,
                &self.curr_padded,
                self.dst_stride,
                self.grid,
                moves.as_slice(),
                &mut self.mask,
            );
        }
        let diff_dirty = self.mask.dirty_count().as_u16();
        let diff_time = t_diff.elapsed();

        let diff_mask = self.mask.clone();
        let older_pending = self.pending.clone();
        self.pending.union_with(&diff_mask);

        // Только реально изменившиеся тайлы (открывшиеся строки) ставим в очередь доводки.
        let due = self.clock_ms.saturating_add(REPEAT_DELAY_MS);
        for idx in diff_mask.iter_dirty() {
            if let Some(left) = self.repeats.get_mut(idx.as_usize()) {
                *left = REPEAT_COUNT;
                self.repeat_due_ms[idx.as_usize()] = due;
            }
        }

        let send_mask = self.pending.clone();
        let mut repeat_mask = TileDirtyMask::new();
        if opts.enable_rir {
            for (i, (&left, &due)) in self.repeats.iter().zip(&self.repeat_due_ms).enumerate() {
                let idx = TileIndex(i as u16);
                if left > 0 && self.clock_ms >= due && !send_mask.is_set(idx) {
                    repeat_mask.set(idx);
                }
            }
            if !self.rir.is_idle() {
                let budget = TileCount(self.grid.total_tiles.as_u16().div_ceil(cfg.rir_divisor));
                self.rir
                    .mark_batch(self.grid, budget, true, &mut repeat_mask);
            }
        }
        let rir_step = repeat_mask.dirty_count().as_u16();

        SendPlan {
            diff_mask,
            send_mask,
            repeat_mask,
            older_pending,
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
    refresh: TileDirtyMask,
    last_current_ms: u64,
    strip_raw: Box<[u8]>,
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
            refresh: TileDirtyMask::new(),
            last_current_ms: 0,
            strip_raw: vec![0; STRIP_RAW_MAX].into_boxed_slice(),
        }
    }

    pub fn reset_epoch(&mut self, shadow: &mut TileShadowBuffer, epoch: MediaEpoch) {
        shadow.reset_epoch(epoch);
        self.copy_rx = CopySequence::new();
        self.refresh.clear();
    }

    /// Тайлы, которые надо перезапросить после пропущенного сдвига.
    pub fn take_refresh(&mut self) -> Option<TileDirtyMask> {
        if self.refresh.is_empty() {
            return None;
        }
        Some(std::mem::take(&mut self.refresh))
    }

    /// Декодирует одну датаграмму сессии `[epoch][moves_len][moves?][tile_batch]` в `shadow`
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
    fn decode_strips(
        &mut self,
        bytes: &[u8],
        shadow: &mut TileShadowBuffer,
        now_ms: u64,
    ) -> Result<(), SessionDecodeError> {
        let (id, mut rest) = bytes
            .split_first_chunk::<2>()
            .ok_or(SessionDecodeError::InvalidStrip)?;
        let frame_id = FrameId::new_masked(u16::from_le_bytes(*id));
        while !rest.is_empty() {
            let (rect, data, tail) =
                StripRect::parse(rest).ok_or(SessionDecodeError::InvalidStrip)?;
            let (ew, eh) = rect.encoded_dims();
            let raw = &mut self.strip_raw[..ew * eh * 3];
            let len = lz4_flex::block::decompress_into(data, raw)
                .map_err(|_| SessionDecodeError::InvalidStrip)?;
            if len != raw.len() {
                return Err(SessionDecodeError::InvalidStrip);
            }
            shadow
                .blit_strip(rect, raw, frame_id, now_ms)
                .ok_or(SessionDecodeError::InvalidStrip)?;
            rest = tail;
        }
        Ok(())
    }

    pub fn decode_datagram_at(
        &mut self,
        datagram: &[u8],
        shadow: &mut TileShadowBuffer,
        now_ms: u64,
    ) -> Result<usize, SessionDecodeError> {
        let [epoch_raw, marker, rest @ ..] = datagram else {
            return Err(SessionDecodeError::EmptyDatagram);
        };
        let is_strip = *marker == STRIP_MARKER;
        let (moves_len_u8, rest) = if is_strip {
            rest.split_first().ok_or(SessionDecodeError::InvalidStrip)?
        } else {
            (marker, rest)
        };
        let moves_len = usize::from(*moves_len_u8);
        let (moves_bytes, batch_bytes) = rest
            .split_at_checked(moves_len)
            .ok_or(SessionDecodeError::InvalidMovesRecord)?;

        // Сбрасываем shadow только на более новую эпоху; запоздавшие датаграммы отбрасываем.
        let epoch = MediaEpoch::new_masked(*epoch_raw);
        if epoch != shadow.active_epoch() {
            let silent = now_ms.saturating_sub(self.last_current_ms) >= EPOCH_TIMEOUT_MS;
            if !epoch.is_newer_than(shadow.active_epoch()) && !silent {
                return Ok(0);
            }
            self.reset_epoch(shadow, epoch);
        }
        self.last_current_ms = now_ms;

        if moves_len > 0 {
            let (seq, frame_id_raw, moves, used) =
                decode_moves(moves_bytes).ok_or(SessionDecodeError::InvalidMovesRecord)?;
            if used != moves_len {
                return Err(SessionDecodeError::InvalidMovesRecord);
            }
            let action = self.copy_rx.accept(seq);
            if action != CopyAction::Ignore {
                shadow
                    .apply_moves(moves.as_slice(), FrameId::new_masked(frame_id_raw), now_ms)
                    .ok_or(SessionDecodeError::MovesOutOfBounds)?;
            }
            if action == CopyAction::Resync {
                let tiles_x = shadow.grid.tiles_x.as_usize();
                self.refresh.mutate_bits(|bits| {
                    for &m in moves.as_slice() {
                        crate::scroll::mark_tiles(m, tiles_x, bits);
                    }
                });
            }
        }

        if is_strip {
            self.decode_strips(batch_bytes, shadow, now_ms)?;
            return Ok(0);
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
    fn big_change_uses_half_res_strips_and_refines() {
        let (w, h) = (320u16, 240u16);
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let epoch = MediaEpoch::new_masked(1);
        let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
        enc.set_motion_quality(5);
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();

        let frame_a = make_solid_frame(w as usize, h as usize, [30, 40, 50]);
        let frame_b = make_frame(w as usize, h as usize, 13);

        let opts = EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: true,
            enable_copy_rect: false,
            force_keyframe: false,
            max_frame_wire_bytes: Some(12 * 1024),
        };

        // 1. Базовый кадр A
        enc.encode_frame(
            &frame_a,
            &cfg,
            opts,
            |d| {
                dec.decode_datagram_at(d, &mut shadow, 0).unwrap();
            },
            |_| {},
        )
        .unwrap();

        // 2. Резкая смена всего экрана на B -> уходит в half-res полосы
        let rep = enc
            .encode_frame(
                &frame_b,
                &cfg,
                opts,
                |d| {
                    dec.decode_datagram_at(d, &mut shadow, 16).unwrap();
                },
                |_| {},
            )
            .unwrap();
        assert!(!rep.skipped);
        assert!(shadow.is_full_for_switch());

        // 3. Дальше экран B статичен -> повторы досылают точную картинку
        for tick in 2..120u64 {
            enc.encode_frame(
                &frame_b,
                &cfg,
                opts,
                |d| {
                    dec.decode_datagram_at(d, &mut shadow, tick * 16).unwrap();
                },
                |_| {},
            )
            .unwrap();
        }
        let mut decoded =
            vec![0u8; enc.grid().padded_height.as_usize() * enc.dst_stride().as_usize()];
        shadow.to_bgra8(&mut decoded, enc.dst_stride().as_usize());
        let wrong = (0..(w as usize * h as usize))
            .filter(|&i| {
                let y = i / w as usize;
                let x = i % w as usize;
                let off = y * enc.dst_stride().as_usize() + x * 4;
                decoded[off].abs_diff(frame_b[i * 4]) > 2
            })
            .count();
        assert_eq!(wrong, 0, "half-res frame was not refined after stop");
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
    fn frames_are_atomic_and_budget_skips_whole_frames() {
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
        let (mut sent, mut skipped) = (0, 0);
        for tick in 0..400usize {
            let frame = make_frame(640, 480, tick.min(300) * 11 % 480);
            let opts = EncodeOptions {
                dt: Millis(16),
                hw_available: false,
                force_420: false,
                enable_rir: true,
                enable_copy_rect: true,
                force_keyframe: false,
                max_frame_wire_bytes: Some(2 * 1024),
            };
            let rep = enc
                .encode_frame(
                    &frame,
                    &cfg,
                    opts,
                    |d| {
                        dec.decode_datagram_at(d, &mut shadow, tick as u64 * 16)
                            .expect("decode");
                    },
                    |_| {},
                )
                .expect("encode");
            assert_eq!(rep.pending_remaining, 0, "frame was cut at tick {tick}");
            if rep.skipped {
                skipped += 1;
            } else {
                sent += 1;
            }
        }
        assert!(sent > 0 && skipped > 0);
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

    fn frame_datagrams(
        enc: &mut TileEncoderSession,
        cfg: &VideoEncoderConfig,
        scroll: usize,
        force_keyframe: bool,
    ) -> Vec<Vec<u8>> {
        let opts = EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: true,
            enable_copy_rect: true,
            force_keyframe,
            max_frame_wire_bytes: None,
        };
        let mut out = Vec::new();
        let frame = make_frame(640, 480, scroll);
        enc.encode_frame(&frame, cfg, opts, |d| out.push(d.to_vec()), |_| {})
            .expect("encode");
        out
    }

    #[test]
    fn lost_scroll_frame_does_not_stall_decoder() {
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
        for scroll in [0, 11] {
            for d in frame_datagrams(&mut enc, &cfg, scroll, false) {
                dec.decode_datagram(&d, &mut shadow).expect("decode");
            }
        }
        let _lost = frame_datagrams(&mut enc, &cfg, 22, false);
        for d in frame_datagrams(&mut enc, &cfg, 33, false) {
            dec.decode_datagram(&d, &mut shadow)
                .expect("decode after gap");
        }
        let refresh = dec.take_refresh().expect("refresh requested");
        assert!(dec.take_refresh().is_none());
        enc.request_retransmit_mask(&refresh);
        assert!(enc.pending_count() > 0);
    }

    #[test]
    fn late_datagram_of_old_epoch_is_dropped() {
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
        let old = frame_datagrams(&mut enc, &cfg, 0, false);
        for d in &old {
            dec.decode_datagram(d, &mut shadow).expect("decode");
        }
        for d in frame_datagrams(&mut enc, &cfg, 0, true) {
            dec.decode_datagram(&d, &mut shadow).expect("decode");
        }
        let epoch = shadow.active_epoch();
        assert_eq!(dec.decode_datagram(&old[0], &mut shadow), Ok(0));
        assert_eq!(shadow.active_epoch(), epoch);
        assert!(shadow.is_full_for_switch());
    }

    #[test]
    fn changed_tiles_are_repeated_then_go_silent() {
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
        let _key = frame_datagrams(&mut enc, &cfg, 0, false);
        // 2 с статики: повторы ключевого кадра уходят, дальше тишина.
        let sent: Vec<usize> = (0..125)
            .map(|_| frame_datagrams(&mut enc, &cfg, 0, false).len())
            .collect();
        assert!(sent.iter().any(|&n| n > 0));
        assert!(sent[60..].iter().all(|&n| n == 0));
        assert!(!enc.has_backlog());
    }

    #[test]
    fn scroll_strips_keep_shadow_exact_on_odd_width() {
        let (w, h) = (366usize, 250usize);
        let mut v = 5u32;
        let base: Vec<u8> = (0..w * h)
            .flat_map(|_| {
                v ^= v << 13;
                v ^= v >> 17;
                v ^= v << 5;
                let g = v as u8;
                [g, g, g, 255]
            })
            .collect();
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let mut enc =
            TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).expect("enc");
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
        let mut frame = base;
        for tick in 0..40u64 {
            let opts = EncodeOptions {
                dt: Millis(16),
                hw_available: false,
                force_420: false,
                enable_rir: false,
                enable_copy_rect: true,
                force_keyframe: false,
                max_frame_wire_bytes: None,
            };
            enc.encode_frame(
                &frame,
                &cfg,
                opts,
                |d| {
                    dec.decode_datagram_at(d, &mut shadow, tick * 16)
                        .expect("decode");
                },
                |_| {},
            )
            .expect("encode");
            let stride = shadow.stride_bytes();
            for y in 0..h {
                for x in 0..w {
                    assert_eq!(
                        shadow.y_plane[y * stride + x],
                        frame[(y * w + x) * 4],
                        "tick {tick} at {x},{y}"
                    );
                }
            }
            frame.rotate_left(if tick < 30 { 11 } else { 5 } * w * 4);
        }
    }

    #[test]
    fn coarse_scroll_is_refined_after_stop() {
        let (w, h) = (320usize, 240usize);
        let mut v = 5u32;
        let base: Vec<u8> = (0..w * h)
            .flat_map(|_| {
                v ^= v << 13;
                v ^= v >> 17;
                v ^= v << 5;
                let g = v as u8;
                [g, g, g, 255]
            })
            .collect();
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let mut enc =
            TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).expect("enc");
        enc.set_motion_quality(5);
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
        let mut frame = base;
        let mut worst_while_moving = 0;
        for tick in 0..100u64 {
            let opts = EncodeOptions {
                dt: Millis(16),
                hw_available: false,
                force_420: false,
                enable_rir: true,
                enable_copy_rect: true,
                force_keyframe: false,
                max_frame_wire_bytes: None,
            };
            enc.encode_frame(
                &frame,
                &cfg,
                opts,
                |d| {
                    dec.decode_datagram_at(d, &mut shadow, tick * 16)
                        .expect("decode");
                },
                |_| {},
            )
            .expect("encode");
            let stride = shadow.stride_bytes();
            let wrong = (0..w * h)
                .filter(|&i| shadow.y_plane[i / w * stride + i % w] != frame[i * 4])
                .count();
            if tick < 20 {
                worst_while_moving = worst_while_moving.max(wrong);
                frame.rotate_left(11 * w * 4);
            } else if tick == 99 {
                assert_eq!(wrong, 0, "not refined after stop");
            }
        }
        assert!(worst_while_moving > 0, "coarse mode was not used");
    }

    fn limited(limit: u32) -> EncodeOptions {
        EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: true,
            enable_copy_rect: true,
            force_keyframe: false,
            max_frame_wire_bytes: Some(limit),
        }
    }

    /// Разреженный серый "текст" (сжимается хорошо) или шум ("картинка").
    fn gray_frame(w: usize, h: usize, noise: bool) -> Vec<u8> {
        let mut v = 5u32;
        (0..w * h)
            .flat_map(|i| {
                v ^= v << 13;
                v ^= v >> 17;
                v ^= v << 5;
                let g = if noise {
                    v as u8
                } else if (i / w) % 20 < 12 && v % 23 == 0 {
                    200
                } else {
                    30
                };
                [g, g, g, 255]
            })
            .collect()
    }

    fn wrong_from_row(shadow: &TileShadowBuffer, frame: &[u8], w: usize, from: usize) -> usize {
        let stride = shadow.stride_bytes();
        (from * w..frame.len() / 4)
            .filter(|&i| shadow.y_plane[i / w * stride + i % w] != frame[i * 4])
            .count()
    }

    #[test]
    fn static_area_is_refined_while_video_keeps_moving() {
        let (w, h) = (640usize, 360usize);
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let mut enc =
            TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).expect("enc");
        enc.set_motion_quality(5);
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
        let mut frame = gray_frame(w, h, true);
        for tick in 0..2500usize {
            for y in 0..96 {
                for x in 0..320 {
                    let g = (x + y * 3 + tick * 17) as u8;
                    frame[(y * w + x) * 4..][..3].fill(g);
                }
            }
            enc.encode_frame(
                &frame,
                &cfg,
                limited(6 * 1024),
                |d| {
                    dec.decode_datagram_at(d, &mut shadow, tick as u64 * 16)
                        .expect("decode");
                },
                |_| {},
            )
            .expect("encode");
        }
        assert_eq!(wrong_from_row(&shadow, &frame, w, 96), 0);
    }

    #[test]
    fn text_stays_sharp_while_scrolling_on_narrow_channel() {
        let (w, h) = (640usize, 480usize);
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let mut enc =
            TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).expect("enc");
        enc.set_motion_quality(5);
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
        let mut frame = gray_frame(w, h, false);
        let mut scrolled = 0;
        for tick in 0..900u64 {
            let moving = tick >= 700;
            if moving {
                frame.rotate_left(11 * w * 4);
            }
            let rep = enc
                .encode_frame(
                    &frame,
                    &cfg,
                    limited(2 * 1024),
                    |d| {
                        dec.decode_datagram_at(d, &mut shadow, tick * 16)
                            .expect("decode");
                    },
                    |_| {},
                )
                .expect("encode");
            if moving && !rep.skipped {
                scrolled += 1;
                assert_eq!(wrong_from_row(&shadow, &frame, w, 0), 0, "tick {tick}");
            }
        }
        assert!(scrolled > 0);
    }

    #[test]
    fn half_res_keyframe_fills_non_aligned_height() {
        let (w, h) = (320usize, 250usize);
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let mut enc =
            TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).expect("enc");
        enc.set_motion_quality(5);
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
        enc.encode_frame(
            &gray_frame(w, h, true),
            &cfg,
            limited(2 * 1024),
            |d| {
                dec.decode_datagram_at(d, &mut shadow, 0).expect("decode");
            },
            |_| {},
        )
        .expect("encode");
        assert!(shadow.is_full_for_switch());
    }
}
