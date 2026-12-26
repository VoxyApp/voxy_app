//! Полосы: только изменившиеся строки (обычно открывшиеся при скролле), без потерь,
//! вместо целых тайлов высотой 16 px.
//!
//! Датаграмма: [epoch][0xFF][moves_len][moves][frame_id u16] и записи
//! [x u16][y u16][w u16][h u8][len u16][lz4: плоскости Y, Co, Cg].

use lz4_flex::block::CompressTable;

use crate::consts::TILE_H;
use crate::tile::ycocg::bgr_to_ycocg;

/// Значение на месте `moves_len`, отличающее датаграмму с полосами (настоящая длина <= 165).
pub const STRIP_MARKER: u8 = 0xFF;
pub const STRIP_HEADER_BYTES: usize = 9;
pub const STRIP_MAX_W: usize = 512;
pub const STRIP_RAW_MAX: usize = STRIP_MAX_W * TILE_H * 3;
const MIN_CHUNK_W: usize = 8;
/// Кусок дороже этого (бит на пиксель) считаем картинкой: текст и UI дешевле.
const PHOTO_BPP: usize = 7;
/// Шаг квантования цветности в грубом режиме.
const CHROMA_STEP: u16 = 16;

/// Грубая копия плоскостей на месте. Формат не меняется, декодеру всё равно.
/// Цветность прореживается 2x2 и округляется так, что серый остаётся серым.
fn coarsen(raw: &mut [u8], w: usize, y_bits: u8) {
    let area = raw.len() / 3;
    let shift = 8 - y_bits.clamp(3, 7);
    let (luma, chroma) = raw.split_at_mut(area);
    for v in luma {
        *v = (*v >> shift << shift) | (1 << (shift - 1));
    }
    for plane in chroma.chunks_exact_mut(area) {
        for i in 0..area {
            let (row, col) = (i / w, i % w);
            // Источник блока 2x2 уже обработан раньше по порядку обхода.
            let from = (row & !1) * w + (col & !1);
            plane[i] = if from == i {
                // Нейтраль CHROMA_BIAS = 128 кратна шагу и потому не смещается.
                let q = (u16::from(plane[i]) + CHROMA_STEP / 2) / CHROMA_STEP * CHROMA_STEP;
                q.min(255) as u8
            } else {
                plane[from]
            };
        }
    }
}

/// Прямоугольник в пикселях, высотой не больше тайла.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl StripRect {
    pub fn write_header(self, len: usize, out: &mut [u8]) {
        out[0..2].copy_from_slice(&(self.x as u16).to_le_bytes());
        out[2..4].copy_from_slice(&(self.y as u16).to_le_bytes());
        out[4..6].copy_from_slice(&(self.w as u16).to_le_bytes());
        out[6] = self.h as u8;
        out[7..9].copy_from_slice(&(len as u16).to_le_bytes());
    }

    /// (прямоугольник, сжатые данные, остаток). Вход недоверенный.
    pub fn parse(buf: &[u8]) -> Option<(Self, &[u8], &[u8])> {
        let (head, rest) = buf.split_first_chunk::<STRIP_HEADER_BYTES>()?;
        let word = |i: usize| usize::from(u16::from_le_bytes([head[i], head[i + 1]]));
        let rect = Self {
            x: word(0),
            y: word(2),
            w: word(4),
            h: usize::from(head[6]),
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
    /// Берёт из начала `rect` самый широкий кусок, чьи сжатые данные не больше `max_len`.
    /// Возвращает кусок и данные; `None`, если даже узкий кусок не влезает.
    pub fn encode_chunk(
        &mut self,
        bgra: &[u8],
        stride: usize,
        rect: StripRect,
        max_len: usize,
        photo_y_bits: u8,
    ) -> Option<(StripRect, &[u8])> {
        let mut w = rect.w.min(STRIP_MAX_W);
        loop {
            let area = w * rect.h;
            let (y_plane, rest) = self.raw[..area * 3].split_at_mut(area);
            let (co_plane, cg_plane) = rest.split_at_mut(area);
            for row in 0..rect.h {
                let at = (rect.y + row) * stride + rect.x * 4;
                let line = bgra.get(at..at + w * 4)?;
                for (col, px) in line.as_chunks::<4>().0.iter().enumerate() {
                    let i = row * w + col;
                    (y_plane[i], co_plane[i], cg_plane[i]) = bgr_to_ycocg(px[0], px[1], px[2]);
                }
            }
            let len = lz4_flex::block::compress_into_with_table(
                &self.raw[..area * 3],
                &mut self.out,
                &mut self.table,
            )
            .ok()?;
            let mut len = len;
            if photo_y_bits < 8 && len * 8 > area * PHOTO_BPP {
                coarsen(&mut self.raw[..area * 3], w, photo_y_bits);
                len = lz4_flex::block::compress_into_with_table(
                    &self.raw[..area * 3],
                    &mut self.out,
                    &mut self.table,
                )
                .ok()?;
            }
            if len <= max_len {
                return Some((StripRect { w, ..rect }, &self.out[..len]));
            }
            if w <= MIN_CHUNK_W {
                return None;
            }
            // Ширину оцениваем по фактическому сжатию: меньше холостых попыток.
            w = (w * max_len / len * 9 / 10).clamp(MIN_CHUNK_W, w - 1);
        }
    }
}
