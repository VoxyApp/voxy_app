use super::plan::SendPlan;
use super::priority::{self, Focus};
use super::stream::StreamDetector;
use crate::consts::{TILE_H, TILE_W};
use crate::control::{AdaptiveController, EarlyAbortReason, FrameEncodeStats, VideoEncoderConfig};
use crate::format::{TileMode, VideoCodecId};
use crate::scroll::{MOVES_MAX_BYTES, ScrollDetector, encode_moves};
use crate::strip::{STRIP_HEADER_BYTES, StripEncoder, StripRect, StripScale};
use crate::tile::batch::TileBatchWriter;
use crate::tile::codec::VoxyTileEncoder;
use crate::tile::diff::{copy_bgra_padded, diff_bgra_frames};
use crate::tile::{RirCursor, TileDirtyMask, TileEncodeError, TileGrid, TileScratch};
use crate::types::{
    FrameId, FrameRef, MediaEpoch, Millis, Pixels, Ratio, Stride, TileCount, TileIndex,
};
use lib_protocol::bytes::BytesMut;
use lib_utils::time::{Duration, Instant};

#[cfg(not(target_arch = "wasm32"))]
use super::pool;
use super::{
    EncodeOptions, FrameHeader, FrameReport, HW_PROBE_INTERVAL_MS, HW_PROBE_MAX_TILES,
    REPEAT_COUNT, REPEAT_DELAY_MS, REPEAT_QUOTA_DIVISOR,
};

pub struct TileEncoderSession {
    pub(super) width: u16,
    pub(super) height: u16,
    pub(super) grid: TileGrid,
    pub(super) dst_stride: Stride,
    pub(super) prev_padded: Vec<u8>,
    pub(super) curr_padded: Vec<u8>,
    pub(super) mask: TileDirtyMask,
    pub(super) rir: RirCursor,
    pub(super) scroll: ScrollDetector,
    pub(super) copy_seq: u16,
    pub(super) adaptive: AdaptiveController,
    pub(super) enc_scratch: Box<TileScratch>,
    pub(super) tile_buf: Vec<u8>,
    pub(super) tile_modes: Vec<TileMode>,
    pub(super) frame_id: FrameId,
    pub(super) has_prev: bool,
    pub(super) need_full_frame: bool,
    pub(super) hw_probe_accum_ms: u32,
    pub(super) pending: TileDirtyMask,
    pub(super) repeats: Box<[u8]>,
    pub(super) repeat_due_ms: Box<[u32]>,
    pub(super) clock_ms: u32,
    /// Остаток бюджета в байтах; отрицательный = долг, кадры пропускаются.
    pub(super) credit: i64,
    /// Был пропуск: последнее изменение ещё не отправлено.
    pub(super) skipped_since_send: bool,
    pub(super) strip_enc: StripEncoder,
    pub(super) focus: Focus,
    pub(super) hot_radius: u16,
    /// Тайлы-картинки (по последнему содержимому): уточняются после текста.
    pub(super) heavy: TileDirtyMask,
    pub(super) stream: StreamDetector,
    /// Что у приёмника пока не точно: грубое, половинное или 4:2:0.
    pub(super) inexact: TileDirtyMask,
    /// Бит яркости для "картинок" в движении; 8 = без потерь.
    pub(super) motion_y_bits: u8,
    pub(super) repeat_order: Vec<TileIndex>,

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) strip_pool: Option<pool::StripPool>,

    pub(super) background_text_share: Ratio,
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
            tile_buf: vec![0u8; cfg.max_tile_payload() + 6],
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
            focus: Focus::default(),
            hot_radius: priority::DEFAULT_HOT_RADIUS,
            heavy: TileDirtyMask::new(),
            stream: StreamDetector::new(total),
            inexact: TileDirtyMask::new(),
            motion_y_bits: 8,
            repeat_order: Vec::with_capacity(total),

            #[cfg(not(target_arch = "wasm32"))]
            strip_pool: pool::StripPool::new(),

            background_text_share: priority::DEFAULT_BACKGROUND_TEXT_SHARE,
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
        self.repeat_due_ms.fill(0);
        self.inexact.clear();
        self.credit = 0;
        self.skipped_since_send = false;
    }

    /// Доля квоты на дальний текст, пока горячие картинки ждут. 0..=1.
    pub const fn set_background_text_share(&mut self, share: Ratio) {
        self.background_text_share = share;
    }

    /// Качество фото-полос во время скролла: 8 = без потерь, 4..7 = грубее и дешевле.
    /// Точная картинка досылается повторами после остановки (нужен `enable_rir`).
    pub const fn set_motion_quality(&mut self, y_bits: u8) {
        self.motion_y_bits = y_bits;
    }

    /// Курсор в пикселях кадра: точная картинка дорисовывается от него наружу.
    pub fn set_cursor(&mut self, cursor: Option<(u16, u16)>) {
        self.focus.set_target(cursor);
    }

    /// Радиус вокруг курсора, где и текст, и картинки уточняются раньше остального. 0 выключает.
    pub fn set_hot_radius(&mut self, radius_px: u16) {
        self.hot_radius = radius_px;
    }

    /// Детектор динамических областей. Пока только наблюдает; по умолчанию выключен.
    pub fn set_stream_detection(&mut self, enabled: bool) {
        self.stream.set_enabled(enabled);
    }

    /// Тайлы, которые детектор считает динамическими.
    pub fn stream_tiles(&self) -> &TileDirtyMask {
        self.stream.tiles()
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

    /// Кодирует один BGRA-кадр целиком в переиспользуемый `out`.
    /// Если кадр пропущен, ушёл в HW-bypass или в нём нет изменений — `out` остаётся пустым.
    /// `on_tile_size` (опционально) получает размер payload каждого закодированного тайла.
    pub fn encode_frame<S>(
        &mut self,
        frame: FrameRef<'_>,
        cfg: &VideoEncoderConfig,
        opts: EncodeOptions,
        out: &mut BytesMut,
        mut on_tile_size: S,
    ) -> Result<FrameReport, TileEncodeError>
    where
        S: FnMut(usize),
    {
        out.clear();

        // 1. Контроль битрейта: начисляем бюджет за dt; при долге пропускаем кадр целиком
        //    (кроме кейфрейма), чтобы не разрывать сдвиги и не портить картинку.
        self.clock_ms = self.clock_ms.saturating_add(opts.dt.0);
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

        // 2. Копируем входной кадр с учётом произвольного stride и добиваем padding до сетки тайлов.
        copy_bgra_padded(
            frame.data,
            Pixels(self.width),
            Pixels(self.height),
            frame.stride,
            &mut self.curr_padded,
            self.dst_stride,
            self.grid,
        );

        // 3. Если активен аппаратный H264Hw — не кодируем тайлы, а только проверяем diff/энтропию
        //    для возможного возврата в VoxyTile.
        if !opts.force_keyframe
            && self.has_prev
            && opts.hw_available
            && self.adaptive.active_codec == VideoCodecId::H264Hw
        {
            return Ok(self.encode_hw_bypass(cfg, opts));
        }

        // 4. Определяем тип кадра (keyframe/delta) и строим план отправки (diff, scroll, RIR).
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
        self.focus.advance(opts.dt.0);
        self.classify_and_carry(&plan);
        if is_keyframe {
            // Ключевой кадр это не движение содержимого.
            self.stream.reset();
        } else {
            self.stream.observe(
                self.clock_ms,
                &plan.diff_mask,
                &self.heavy,
                plan.moves.as_slice(),
                self.grid.tiles_x.as_usize(),
            );
        }
        self.frame_id = self.frame_id.next();
        let frame_id = self.frame_id;
        let epoch = self.adaptive.epoch;

        // 5. Кодируем запись сдвигов (CopyRect), если детектор скролла нашёл перемещения.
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

        let max_tile_payload = cfg.max_tile_payload();
        if self.tile_buf.len() < max_tile_payload + 6 {
            self.tile_buf.resize(max_tile_payload + 6, 0);
        }
        let prefer_packed = cfg.power_profile.prefer_packed_over_raw();
        let planned_diff_dirty = TileCount(plan.diff_dirty);

        let mut stats = FrameEncodeStats::new();
        let mut diff_stats = FrameEncodeStats::new();
        let mut payload_bytes = 0usize;
        let mut enc_time = Duration::ZERO;
        let mut early_abort: Option<EarlyAbortReason> = None;

        // 6. Делим изменённые тайлы между обычными тайлами (`send_mask`) и полосами (`strip_mask`).
        //    При перегрузке канала всё новое уходит в half-res полосы и ставится в очередь повторов.
        let mut send_mask = plan.send_mask.clone();
        let mut strip_mask = TileDirtyMask::new();
        let scale = match opts.max_frame_wire_bytes {
            Some(limit) if opts.enable_rir && self.motion_y_bits < 8 => {
                self.choose_scale(&plan, limit as usize)
            }
            _ => StripScale::Full,
        };

        let due = self.clock_ms.saturating_add(REPEAT_DELAY_MS);
        for idx in plan.send_mask.iter_dirty() {
            // Очень большое изменение: сначала быстро показать всё грубо, а текст
            // уточнить первым. Иначе первый кадр втрое тяжелее и экран дольше пуст.
            let light = !self.heavy.is_set(idx) && scale != StripScale::Half;
            let partial = !plan.moves.as_slice().is_empty()
                && plan.diff_mask.is_set(idx)
                && !plan.older_pending.is_set(idx)
                && self.strip_rows(&plan, idx).is_some();
            // Текст идёт полосами без потерь и без лимита MTU. Картинки: полосами,
            // только если кадр перегружен или изменилась часть строк.
            if !(light || partial || scale != StripScale::Full) {
                continue;
            }
            strip_mask.set(idx);
            send_mask.clear_bit(idx);
            self.pending.clear_bit(idx);
            stats.record_tile(TileMode::Sub444);
            self.tile_modes[idx.as_usize()] = TileMode::Sub444;

            if light {
                // Только полный тайл гарантирует, что у приёмника всё точно.
                if !partial {
                    self.inexact.clear_bit(idx);
                }
            } else if scale != StripScale::Full || self.motion_y_bits < 8 {
                self.inexact.set(idx);
                if opts.enable_rir
                    && let Some(left) = self.repeats.get_mut(idx.as_usize())
                {
                    *left = REPEAT_COUNT;
                    self.repeat_due_ms[idx.as_usize()] = due;
                }
            }
        }

        // 7. Пишем заголовок кадра, сдвиги и резервируем 4 байта под длину секции тайлов.
        let header = FrameHeader::new(
            is_keyframe,
            frame_id,
            epoch,
            self.width,
            self.height,
            moves_len as u8,
        );
        out.extend_from_slice(&header.to_bytes());
        if moves_len > 0 {
            out.extend_from_slice(&moves_record[..moves_len]);
        }

        let tiles_len_pos = out.len();
        out.extend_from_slice(&0u32.to_le_bytes());
        let tiles_start = out.len();

        // 8. Собираем порядок обхода: сначала обязательные тайлы, затем повторы (RIR / доводка).
        //    Уже точные тайлы не повторяем. Сначала текст, затем картинки; от курсора наружу.
        let scroll_up = plan.moves.as_slice().iter().any(|m| m.dy < 0);
        let mut repeat_order = std::mem::take(&mut self.repeat_order);
        repeat_order.clear();
        for idx in plan.repeat_mask.iter_dirty() {
            if self.inexact.is_set(idx) {
                repeat_order.push(idx);
            } else if let Some(left) = self.repeats.get_mut(idx.as_usize()) {
                *left = 0;
            }
        }
        let tiles_x = self.grid.tiles_x.as_usize();
        let total = self.grid.total_tiles.as_usize();
        // unstable-сортировка работает на месте, без аллокаций.
        repeat_order.sort_unstable_by_key(|&idx| {
            let distance = self.focus.distance(idx, tiles_x, total, scroll_up);
            (self.tier_of(idx), distance, idx.0)
        });

        let idle = send_mask.is_empty() && strip_mask.is_empty();
        let repeat_quota = opts.max_frame_wire_bytes.map(|limit| {
            let floor = limit as usize / REPEAT_QUOTA_DIVISOR;
            if idle {
                usize::try_from(self.credit).unwrap_or(0).max(floor)
            } else {
                floor
            }
        });

        // 9. Кодируем тайлы напрямую в `out`, следя за ранним уходом в H264Hw.
        for idx in send_mask.iter_dirty() {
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
            if enc.subheader.mode == TileMode::Sub444 {
                self.inexact.clear_bit(idx);
            } else {
                self.inexact.set(idx);
            }
            if plan.diff_mask.is_set(idx) {
                diff_stats.record_tile(enc.subheader.mode);
            }
            self.tile_modes[idx.as_usize()] = enc.subheader.mode;
            payload_bytes += enc.payload_len;
            on_tile_size(enc.payload_len);

            let payload = &self.enc_scratch.compressed[..enc.payload_len];
            let mut batch = TileBatchWriter::new(&mut self.tile_buf);
            let pushed = batch.try_push(enc.subheader, payload);
            debug_assert!(pushed);
            let n = batch.len();
            out.extend_from_slice(&self.tile_buf[..n]);

            if plan.diff_dirty > 0 {
                diff_stats.wire_bytes = out.len() as u32;
            }

            self.pending.clear_bit(idx);
            // Отсчёт паузы до точного повтора начинается с фактической отправки.
            if let Some(due) = self.repeat_due_ms.get_mut(idx.as_usize()) {
                *due = self.clock_ms.saturating_add(REPEAT_DELAY_MS);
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
        }

        if early_abort.is_some() {
            self.repeat_order = repeat_order;
        } else {
            // Длина секции тайлов известна: дальше идут только полосы.
            let tiles_len = (out.len() - tiles_start) as u32;
            out[tiles_len_pos..tiles_len_pos + 4].copy_from_slice(&tiles_len.to_le_bytes());

            let t_enc = Instant::now();
            if !strip_mask.is_empty() {
                payload_bytes += self.write_strips(&plan, &strip_mask, scale, out);
            }
            payload_bytes +=
                self.write_tiered_repeats(&repeat_order, repeat_quota, &mut stats, out);
            enc_time += t_enc.elapsed();
            self.repeat_order = repeat_order;
        }

        // 10. Если сработал early abort — очищаем `out` и переключаемся на H264Hw.
        if let Some(reason) = early_abort {
            out.clear();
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

        // 12. Если в кадре не было данных — очищаем буфер; иначе списываем бюджет и оцениваем кодек.
        // Заголовок, сдвиги и 4 байта длины: больше ничего не добавилось.
        if out.len() == tiles_start && moves_len == 0 {
            out.clear();
        } else {
            stats.wire_bytes = out.len() as u32;
            stats.datagram_count = 1;
            if plan.diff_dirty > 0 {
                diff_stats.wire_bytes = stats.wire_bytes;
            }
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

    /// Повторы идут полосами в полном разрешении без потерь: тайловый кодек для "шумных"
    /// тайлов выбирает 4:2:0, и точной картинки после остановки не было бы.
    fn tier_of(&self, idx: TileIndex) -> u8 {
        let tiles_x = self.grid.tiles_x.as_usize();
        let hot = self.focus.is_hot(idx, tiles_x, self.hot_radius);
        priority::tier(hot, self.heavy.is_set(idx))
    }

    /// Сколько байт квоты зарезервировать под дальний текст, пока горячие картинки ждут.
    /// `quota = None` означает "без лимита" — резерв не нужен, отдаём всё.
    #[inline]
    fn background_text_budget(quota: Option<usize>, share: Ratio, remaining: usize) -> usize {
        share.budget(quota, remaining)
    }

    /// `order` отсортирован по очерёдности. Горячие картинки не ждут весь дальний текст:
    /// он идёт параллельно, но только на свою долю квоты.
    fn write_tiered_repeats(
        &mut self,
        order: &[TileIndex],
        quota: Option<usize>,
        stats: &mut FrameEncodeStats,
        out: &mut BytesMut,
    ) -> usize {
        let pictures_at = order.partition_point(|&i| self.tier_of(i) < priority::HOT_PICTURE);
        let cold_at = order.partition_point(|&i| self.tier_of(i) < priority::COLD_TEXT);
        let far_at = order.partition_point(|&i| self.tier_of(i) < priority::COLD_PICTURE);
        let hot_text = &order[..pictures_at];
        let hot_pictures = &order[pictures_at..cold_at];
        let cold_text = &order[cold_at..far_at];
        let far_pictures = &order[far_at..];

        let limit = quota.unwrap_or(usize::MAX);
        let mut spent = self.write_exact_repeats(hot_text, limit, stats, out).0;

        // Доля дальнего текста резервируется до горячих картинок, чтобы он не голодал.
        let mut background = 0;
        if !hot_pictures.is_empty() && spent < limit {
            let share =
                Self::background_text_budget(quota, self.background_text_share, limit - spent);
            let (bytes, sent) = self.write_exact_repeats(cold_text, share, stats, out);
            spent += bytes;
            background = sent;
        }
        for group in [hot_pictures, &cold_text[background..], far_pictures] {
            if spent >= limit {
                break;
            }
            spent += self.write_exact_repeats(group, limit - spent, stats, out).0;
        }
        spent
    }

    /// Пишет тайлы по порядку, пока не израсходован `limit`. Возвращает (байты, число тайлов).
    fn write_exact_repeats(
        &mut self,
        order: &[TileIndex],
        limit: usize,
        stats: &mut FrameEncodeStats,
        out: &mut BytesMut,
    ) -> (usize, usize) {
        let tiles_x = self.grid.tiles_x.as_usize();
        let stride = self.dst_stride.as_usize();
        let mut header = [0u8; STRIP_HEADER_BYTES];
        let (mut spent, mut sent) = (0, 0);
        for &idx in order {
            if spent >= limit {
                break;
            }
            let i = idx.as_usize();
            // Тайл целиком вместе с выравниванием: приёмник считает его заполненным.
            let rect = StripRect {
                x: i % tiles_x * TILE_W,
                y: i / tiles_x * TILE_H,
                w: TILE_W,
                h: TILE_H,
                half: false,
            };
            let Some((chunk, data)) = self.strip_enc.encode_chunk(
                &self.curr_padded,
                stride,
                rect,
                usize::from(u16::MAX),
                8,
                StripScale::Full,
                TILE_W,
            ) else {
                sent += 1;
                continue;
            };
            chunk.write_header(data.len(), &mut header);
            out.extend_from_slice(&header);
            out.extend_from_slice(data);
            spent += data.len() + STRIP_HEADER_BYTES;

            stats.record_tile(TileMode::Sub444);
            self.tile_modes[i] = TileMode::Sub444;
            self.pending.clear_bit(idx);
            self.inexact.clear_bit(idx);
            self.repeats[i] = self.repeats[i].saturating_sub(1);
            self.repeat_due_ms[i] = self.clock_ms.saturating_add(REPEAT_DELAY_MS);

            sent += 1;
        }
        (spent, sent)
    }

    /// Обновляет класс изменившихся тайлов и переносит неточность вместе со сдвигами.
    fn classify_and_carry(&mut self, plan: &SendPlan) {
        let tiles_x = self.grid.tiles_x.as_usize();
        let moves = plan.moves.as_slice();
        self.inexact.mutate_bits(|bits| {
            for &m in moves {
                crate::scroll::propagate_pending(m, tiles_x, bits);
            }
        });
        let mut changed = plan.diff_mask.clone();
        changed.mutate_bits(|bits| {
            for &m in moves {
                crate::scroll::mark_tiles(m, tiles_x, bits);
            }
        });
        let stride = self.dst_stride.as_usize();
        for idx in changed.iter_dirty() {
            let i = idx.as_usize();
            if priority::is_heavy(&self.curr_padded, stride, i % tiles_x, i / tiles_x) {
                self.heavy.set(idx);
            } else {
                self.heavy.clear_bit(idx);
            }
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
}

#[cfg(test)]
mod tests {
    use crate::{tile::session::TileEncoderSession, types::Ratio};

    #[test]
    fn background_text_budget_respects_share_and_remaining() {
        assert_eq!(
            TileEncoderSession::background_text_budget(None, Ratio::from_f32(0.33), 1000),
            1000
        );
        assert_eq!(
            TileEncoderSession::background_text_budget(Some(12_000), Ratio::from_f32(0.33), 12_000),
            3_960
        );
        assert_eq!(
            TileEncoderSession::background_text_budget(Some(12_000), Ratio::from_f32(0.33), 1_000),
            1_000
        );
        assert_eq!(
            TileEncoderSession::background_text_budget(Some(12_000), Ratio::from_f32(0.0), 12_000),
            0
        );
        assert_eq!(
            TileEncoderSession::background_text_budget(Some(12_000), Ratio::from_f32(1.0), 12_000),
            12_000
        );
    }
}
