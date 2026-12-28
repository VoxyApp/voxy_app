//! Полосы: только изменившиеся строки (обычно открывшиеся при скролле), без потерь,
//! вместо целых тайлов высотой 16 px.
//!
//! Внутри кадра `BytesMut` полосы идут в хвостовой секции записями
//! `[x u16][y u16][w u16][h|half u8][len u16][lz4: плоскости Y, Co, Cg]`.

use lz4_flex::block::CompressTable;

use crate::consts::{TILE_H, TILE_W};
use crate::tile::ycocg::bgr_to_ycocg;

/// Устаревший маркер датаграммного режима (сохранён для совместимости/тестов).
#[allow(dead_code)]
pub const STRIP_MARKER: u8 = 0xFF;
pub const STRIP_HEADER_BYTES: usize = 9;
pub const STRIP_MAX_W: usize = 512;
pub const STRIP_RAW_MAX: usize = STRIP_MAX_W * TILE_H * 3;
pub const STRIP_HALF_FLAG: u8 = 0x80;

const MIN_CHUNK_W: usize = 8;
/// Кусок дороже этого (бит на пиксель) считаем картинкой: текст и UI дешевле.
const PHOTO_BPP: usize = 7;
/// Шаг квантования цветности в грубом режиме.
const CHROMA_STEP: u16 = 16;

/// Больший разброс цветности в блоке 2x2 означает край: такой блок не прореживаем.
const CHROMA_EDGE: u8 = 24;

/// Обновляет подсказку ширины следующего куска по результату текущего.
#[inline]
pub fn next_hint_w(chunk_w: usize, data_len: usize, max_len: usize) -> usize {
    if data_len * 2 < max_len {
        (chunk_w * 2).min(STRIP_MAX_W)
    } else if data_len * 4 <= max_len * 3 {
        chunk_w.saturating_add(TILE_W).min(STRIP_MAX_W)
    } else {
        chunk_w
    }
}

/// Грубая копия плоскостей на месте. Формат не меняется, декодеру всё равно.
///
/// Ровный фон и края остаются точными: упрощается только то, что и так "шумит".
fn coarsen(raw: &mut [u8], w: usize, y_bits: u8) {
    let area = raw.len() / 3;
    let shift = 8 - y_bits.clamp(3, 7);
    let (luma, chroma) = raw.split_at_mut(area);

    for row in luma.chunks_exact_mut(w) {
        let mut left = None;
        for col in 0..w {
            let v = row[col];
            // Пиксель из ровного участка не трогаем: иначе на фоне появляются полосы.
            let flat = left == Some(v) || (col + 1 < w && row[col + 1] == v);
            left = Some(v);
            if !flat {
                row[col] = (v >> shift << shift) | (1 << (shift - 1));
            }
        }
    }

    for plane in chroma.chunks_exact_mut(area) {
        let h = area / w;
        for row in (0..h).step_by(2) {
            for col in (0..w).step_by(2) {
                let at = [
                    row * w + col,
                    row * w + (col + 1).min(w - 1),
                    (row + 1).min(h - 1) * w + col,
                    (row + 1).min(h - 1) * w + (col + 1).min(w - 1),
                ];
                let block = at.map(|i| plane[i]);
                let (lo, hi) = block
                    .iter()
                    .fold((u8::MAX, 0), |(lo, hi), &v| (lo.min(v), hi.max(v)));
                if hi - lo > CHROMA_EDGE {
                    continue;
                }
                let mean = (block.iter().map(|&v| u16::from(v)).sum::<u16>() + 2) / 4;
                // Нейтраль CHROMA_BIAS = 128 кратна шагу и потому не смещается.
                let q = (mean + CHROMA_STEP / 2) / CHROMA_STEP * CHROMA_STEP;
                for i in at {
                    plane[i] = q.min(255) as u8;
                }
            }
        }
    }
}

/// Как кодировать полосу.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripScale {
    Full,
    /// Половинное разрешение только для кусков, похожих на картинку: текст остаётся чётким.
    HalfPhotos,
    /// Всё в половинном разрешении: кадр слишком велик для канала.
    Half,
}

/// Прямоугольник в пикселях, высотой не больше тайла.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub half: bool,
}

impl StripRect {
    #[inline]
    pub const fn encoded_dims(self) -> (usize, usize) {
        if self.half {
            (self.w.div_ceil(2), self.h.div_ceil(2))
        } else {
            (self.w, self.h)
        }
    }

    pub fn write_header(self, len: usize, out: &mut [u8]) {
        out[0..2].copy_from_slice(&(self.x as u16).to_le_bytes());
        out[2..4].copy_from_slice(&(self.y as u16).to_le_bytes());
        out[4..6].copy_from_slice(&(self.w as u16).to_le_bytes());
        out[6] = (self.h as u8) | if self.half { STRIP_HALF_FLAG } else { 0 };
        out[7..9].copy_from_slice(&(len as u16).to_le_bytes());
    }

    /// (прямоугольник, сжатые данные, остаток). Вход недоверенный.
    pub fn parse(buf: &[u8]) -> Option<(Self, &[u8], &[u8])> {
        let (head, rest) = buf.split_first_chunk::<STRIP_HEADER_BYTES>()?;
        let word = |i: usize| usize::from(u16::from_le_bytes([head[i], head[i + 1]]));
        let half = (head[6] & STRIP_HALF_FLAG) != 0;
        let rect = Self {
            x: word(0),
            y: word(2),
            w: word(4),
            h: usize::from(head[6] & !STRIP_HALF_FLAG),
            half,
        };
        if rect.w == 0 || rect.w > STRIP_MAX_W || rect.h == 0 || rect.h > TILE_H {
            return None;
        }
        let (data, tail) = rest.split_at_checked(word(7))?;
        Some((rect, data, tail))
    }
}

/// Все буферы выделяются один раз.
pub struct StripEncoder {
    raw: Box<[u8]>,
    out: Box<[u8]>,
    table: CompressTable,
}

impl std::fmt::Debug for StripEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StripEncoder").finish_non_exhaustive()
    }
}

impl Default for StripEncoder {
    fn default() -> Self {
        let out_len = lz4_flex::block::get_maximum_output_size(STRIP_RAW_MAX);
        Self {
            raw: vec![0; STRIP_RAW_MAX].into_boxed_slice(),
            out: vec![0; out_len].into_boxed_slice(),
            table: CompressTable::small(),
        }
    }
}

impl StripEncoder {
    fn compress(&mut self, area: usize) -> Option<usize> {
        lz4_flex::block::compress_into_with_table(
            &self.raw[..area * 3],
            &mut self.out,
            &mut self.table,
        )
        .ok()
    }

    /// Заполняет `raw` плоскостями куска (с усреднением 2x2, если `half`) и сжимает.
    fn compress_planes(
        &mut self,
        bgra: &[u8],
        stride: usize,
        rect: StripRect,
        photo_y_bits: u8,
    ) -> Option<usize> {
        let (w, (ew, eh)) = (rect.w, rect.encoded_dims());
        let area = ew * eh;
        let (y_plane, rest) = self.raw[..area * 3].split_at_mut(area);
        let (co_plane, cg_plane) = rest.split_at_mut(area);
        for ey in 0..eh {
            let (top, bottom) = if rect.half {
                (ey * 2, (ey * 2 + 1).min(rect.h - 1))
            } else {
                (ey, ey)
            };
            let line = |y: usize| {
                let at = (rect.y + y) * stride + rect.x * 4;
                bgra.get(at..at + w * 4)
            };
            let (row0, row1) = (line(top)?, line(bottom)?);
            for ex in 0..ew {
                let i = ey * ew + ex;
                let (b, g, r) = if rect.half {
                    let x0 = ex * 8;
                    let x1 = (ex * 2 + 1).min(w - 1) * 4;
                    let avg = |c: usize| {
                        let sum = u16::from(row0[x0 + c])
                            + u16::from(row0[x1 + c])
                            + u16::from(row1[x0 + c])
                            + u16::from(row1[x1 + c]);
                        ((sum + 2) >> 2) as u8
                    };
                    (avg(0), avg(1), avg(2))
                } else {
                    (row0[ex * 4], row0[ex * 4 + 1], row0[ex * 4 + 2])
                };
                (y_plane[i], co_plane[i], cg_plane[i]) = bgr_to_ycocg(b, g, r);
            }
        }
        if rect.half && photo_y_bits < 8 {
            coarsen(&mut self.raw[..area * 3], ew, photo_y_bits);
        }
        self.compress(area)
    }

    /// Берёт из начала `rect` самый широкий кусок, чьи сжатые данные не больше `max_len`.
    /// Возвращает кусок и данные; `None`, если даже узкий кусок не влезает.
    #[allow(clippy::too_many_arguments)]
    pub fn encode_chunk(
        &mut self,
        bgra: &[u8],
        stride: usize,
        rect: StripRect,
        max_len: usize,
        photo_y_bits: u8,
        scale: StripScale,
        hint_w: usize,
    ) -> Option<(StripRect, &[u8])> {
        let mut w = rect.w.min(STRIP_MAX_W).min(hint_w.max(MIN_CHUNK_W));
        if w >= TILE_W && w < rect.w {
            w -= w % TILE_W;
        }

        loop {
            let mut chunk = StripRect {
                w,
                half: scale == StripScale::Half,
                ..rect
            };
            let mut len = self.compress_planes(bgra, stride, chunk, photo_y_bits)?;
            let is_photo = len * 8 > chunk.w * chunk.h * PHOTO_BPP;
            if is_photo {
                if scale == StripScale::HalfPhotos {
                    chunk.half = true;
                    len = self.compress_planes(bgra, stride, chunk, photo_y_bits)?;
                } else if !chunk.half && photo_y_bits < 8 {
                    coarsen(
                        &mut self.raw[..chunk.w * chunk.h * 3],
                        chunk.w,
                        photo_y_bits,
                    );
                    len = self.compress(chunk.w * chunk.h)?;
                }
            }

            if len <= max_len {
                return Some((chunk, &self.out[..len]));
            }

            if w <= MIN_CHUNK_W {
                return None;
            }
            w = (w * max_len / len * 9 / 10).clamp(MIN_CHUNK_W, w - 1);
            // Границы кусков по тайлам: иначе ни одна полоса не покрывает тайл целиком.
            if w >= TILE_W {
                w -= w % TILE_W;
            }
        }
    }
}
