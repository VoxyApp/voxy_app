use crate::consts::{TILE_BATCH_ENTRY_OVERHEAD, TILE_SUBHEADER_BYTES};
use crate::format::TileSubheader;

/// Формат тела датаграммы VoxyTile (после 16-байтного DatagramHeader):
/// последовательность записей `[TileSubheader: 4 Б][payload_len: u16 LE][payload: payload_len Б]`.
pub struct TileBatchWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
    tile_count: u16,
}

impl<'a> TileBatchWriter<'a> {
    #[inline(always)]
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self {
            buf,
            pos: 0,
            tile_count: 0,
        }
    }

    #[inline(always)]
    pub fn clear(&mut self) {
        self.pos = 0;
        self.tile_count = 0;
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.pos == 0
    }

    #[inline(always)]
    pub fn tile_count(&self) -> u16 {
        self.tile_count
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.pos
    }

    #[inline(always)]
    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    /// Пытается дописать тайл в текущую датаграмму.
    /// Возвращает `false`, если места не хватает (вызывающий отправляет текущий батч, вызывает `clear` и повторяет).
    #[inline]
    pub fn try_push(&mut self, subheader: TileSubheader, payload: &[u8]) -> bool {
        if payload.len() > u16::MAX as usize {
            return false;
        }
        let needed = TILE_BATCH_ENTRY_OVERHEAD + payload.len();
        if self.pos + needed > self.buf.len() {
            return false;
        }

        let hdr = subheader.to_le_bytes();
        let len_bytes = (payload.len() as u16).to_le_bytes();

        self.buf[self.pos..self.pos + TILE_SUBHEADER_BYTES].copy_from_slice(&hdr);
        self.pos += TILE_SUBHEADER_BYTES;
        self.buf[self.pos..self.pos + 2].copy_from_slice(&len_bytes);
        self.pos += 2;
        self.buf[self.pos..self.pos + payload.len()].copy_from_slice(payload);
        self.pos += payload.len();
        self.tile_count += 1;
        true
    }

    #[inline(always)]
    pub fn as_slice(&self) -> &[u8] {
        &self.buf[..self.pos]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileBatchError {
    TruncatedEntryHeader,
    TruncatedPayload { declared: usize, available: usize },
}

pub struct TileBatchIter<'a> {
    data: &'a [u8],
    offset: usize,
}

impl<'a> TileBatchIter<'a> {
    #[inline(always)]
    pub const fn new(data: &'a [u8]) -> Self {
        Self { data, offset: 0 }
    }
}

impl<'a> Iterator for TileBatchIter<'a> {
    type Item = Result<(TileSubheader, &'a [u8]), TileBatchError>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.offset >= self.data.len() {
            return None;
        }

        let rem = self.data.len() - self.offset;
        if rem < TILE_BATCH_ENTRY_OVERHEAD {
            self.offset = self.data.len();
            return Some(Err(TileBatchError::TruncatedEntryHeader));
        }

        let subheader = TileSubheader::from_le_bytes([
            self.data[self.offset],
            self.data[self.offset + 1],
            self.data[self.offset + 2],
            self.data[self.offset + 3],
        ]);
        let payload_len =
            u16::from_le_bytes([self.data[self.offset + 4], self.data[self.offset + 5]]) as usize;
        self.offset += TILE_BATCH_ENTRY_OVERHEAD;

        let available = self.data.len() - self.offset;
        if available < payload_len {
            self.offset = self.data.len();
            return Some(Err(TileBatchError::TruncatedPayload {
                declared: payload_len,
                available,
            }));
        }

        let payload = &self.data[self.offset..self.offset + payload_len];
        self.offset += payload_len;
        Some(Ok((subheader, payload)))
    }
}
