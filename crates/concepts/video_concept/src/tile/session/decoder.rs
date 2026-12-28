use crate::scroll::{CopyAction, CopySequence, decode_moves};
use crate::shadow::TileShadowBuffer;
use crate::strip::{STRIP_RAW_MAX, StripRect};
use crate::tile::batch::TileBatchIter;
use crate::tile::codec::VoxyTileDecoder;
use crate::tile::{TileDirtyMask, TileGrid, TileScratch};
use crate::types::{FrameId, MediaEpoch, Pixels};
use lib_utils::time::Instant;

use super::{
    DecodedFrame, EPOCH_TIMEOUT_MS, FrameHeader, SessionDecodeError, header::FRAME_HEADER_SIZE,
};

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

    /// Декодирует единое сообщение кадра в `shadow`
    /// с монотонным временем от старта сессии (совместимо с `wasm32`).
    pub fn decode_frame(
        &mut self,
        frame: &[u8],
        shadow: &mut TileShadowBuffer,
    ) -> Result<DecodedFrame, SessionDecodeError> {
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        self.decode_frame_at(frame, shadow, now_ms)
    }

    fn decode_strips(
        &mut self,
        mut rest: &[u8],
        frame_id: FrameId,
        shadow: &mut TileShadowBuffer,
        now_ms: u64,
    ) -> Result<(), SessionDecodeError> {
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

    /// Детерминированный вариант с явным `now_ms` (для тестов и ручного контроля времени).
    pub fn decode_frame_at(
        &mut self,
        frame: &[u8],
        shadow: &mut TileShadowBuffer,
        now_ms: u64,
    ) -> Result<DecodedFrame, SessionDecodeError> {
        if frame.is_empty() {
            return Err(SessionDecodeError::EmptyFrame);
        }

        // 1. Разбираем заголовок кадра и режем буфер на секции: [moves][tiles][strips].
        let header = FrameHeader::from_bytes(frame)?;
        let rest = &frame[FRAME_HEADER_SIZE..];
        let moves_len = usize::from(header.moves_len);

        let (moves_bytes, rest) = rest
            .split_at_checked(moves_len)
            .ok_or(SessionDecodeError::InvalidMovesRecord)?;
        let (tiles_len_bytes, rest) = rest
            .split_first_chunk::<4>()
            .ok_or(SessionDecodeError::TruncatedFrame)?;
        let tiles_len = u32::from_le_bytes(*tiles_len_bytes) as usize;
        let (tiles_bytes, strips_bytes) = rest
            .split_at_checked(tiles_len)
            .ok_or(SessionDecodeError::TruncatedFrame)?;

        // Размер сверяем до любых изменений shadow. Устаревший кадр ниже просто игнорируется.
        let fits = TileGrid::from_dimensions(Pixels(header.width), Pixels(header.height))
            .is_some_and(|grid| {
                grid.tiles_x.as_u16() == shadow.grid.tiles_x.as_u16()
                    && grid.tiles_y.as_u16() == shadow.grid.tiles_y.as_u16()
            });

        // 2. Проверяем эпоху: сбрасываем shadow только на более новую, устаревшие кадры игнорируем.
        if header.epoch != shadow.active_epoch() {
            let silent = now_ms.saturating_sub(self.last_current_ms) >= EPOCH_TIMEOUT_MS;
            if !header.epoch.is_newer_than(shadow.active_epoch()) && !silent {
                return Ok(DecodedFrame {
                    is_keyframe: header.flags.is_keyframe(),
                    frame_id: header.frame_id,
                    epoch: header.epoch,
                    width: header.width,
                    height: header.height,
                    decoded_tiles: 0,
                    stale_epoch: true,
                });
            }
            if fits {
                self.reset_epoch(shadow, header.epoch);
            }
        }
        if !fits {
            return Err(SessionDecodeError::ResolutionMismatch {
                width: header.width,
                height: header.height,
            });
        }
        self.last_current_ms = now_ms;

        // 3. Применяем сдвиги (CopyRect), если они есть в кадре.
        if moves_len > 0 {
            let (seq, move_frame_id, moves, used) =
                decode_moves(moves_bytes).ok_or(SessionDecodeError::InvalidMovesRecord)?;
            if used != moves_len {
                return Err(SessionDecodeError::InvalidMovesRecord);
            }
            let action = self.copy_rx.accept(seq);
            if action != CopyAction::Ignore {
                shadow
                    .apply_moves(moves.as_slice(), FrameId::new_masked(move_frame_id), now_ms)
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

        // 4. Декодируем тайлы.
        let mut decoded_tiles = 0usize;
        for item in TileBatchIter::new(tiles_bytes) {
            let (sub, payload) = item.map_err(SessionDecodeError::Batch)?;
            VoxyTileDecoder::decode_tile(sub, payload, shadow, &mut self.dec_scratch, now_ms)
                .map_err(SessionDecodeError::Tile)?;
            decoded_tiles += 1;
        }

        // 5. Декодируем полосы (strips), если они присутствуют в хвосте кадра.
        if !strips_bytes.is_empty() {
            self.decode_strips(strips_bytes, header.frame_id, shadow, now_ms)?;
        }

        Ok(DecodedFrame {
            is_keyframe: header.flags.is_keyframe(),
            frame_id: header.frame_id,
            epoch: header.epoch,
            width: header.width,
            height: header.height,
            decoded_tiles,
            stale_epoch: false,
        })
    }
}
