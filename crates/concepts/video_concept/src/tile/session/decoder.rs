use crate::scroll::{CopyAction, CopySequence, decode_moves};
use crate::shadow::TileShadowBuffer;
use crate::strip::{STRIP_MARKER, STRIP_RAW_MAX, StripRect};
use crate::tile::batch::TileBatchIter;
use crate::tile::codec::VoxyTileDecoder;
use crate::tile::{TileDirtyMask, TileScratch};
use crate::types::{FrameId, MediaEpoch};
use lib_utils::time::Instant;

use super::{EPOCH_TIMEOUT_MS, SessionDecodeError};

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

    /// Детерминированный вариант с явным `now_ms` (для тестов и ручного контроля времени).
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
