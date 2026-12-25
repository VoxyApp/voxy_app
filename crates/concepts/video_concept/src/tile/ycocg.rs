use crate::consts::{
    TILE_CHROMA_H, TILE_CHROMA_PIXELS, TILE_CHROMA_W, TILE_H, TILE_PACKED_420_BYTES,
    TILE_PACKED_CHROMA_BYTES, TILE_PACKED_Y_BYTES, TILE_PIXELS, TILE_RAW_420_BYTES, TILE_W,
};
use crate::tile::TileScratch;

const CHROMA_BIAS: i32 = 128;

#[inline(always)]
pub const fn bgr_to_ycocg(b: u8, g: u8, r: u8) -> (u8, u8, u8) {
    let b = b as i32;
    let g = g as i32;
    let r = r as i32;

    let co_s = (r - b) >> 1; // -128..=127
    let t = (r + b) >> 1; // 0..=255
    let cg_s = (g - t) >> 1; // -128..=127
    let y = (g + t) >> 1; // 0..=255

    (
        y as u8,
        (co_s + CHROMA_BIAS) as u8,
        (cg_s + CHROMA_BIAS) as u8,
    )
}

#[inline(always)]
pub const fn ycocg_to_bgr(y: u8, co: u8, cg: u8) -> (u8, u8, u8) {
    let y = y as i32;
    let co_s = co as i32 - CHROMA_BIAS;
    let cg_s = cg as i32 - CHROMA_BIAS;

    let t = y - cg_s;
    let g = clamp_u8(y + cg_s);
    let r = clamp_u8(t + co_s);
    let b = clamp_u8(t - co_s);
    (b, g, r)
}

#[inline(always)]
const fn clamp_u8(v: i32) -> u8 {
    if v < 0 {
        0
    } else if v > 255 {
        255
    } else {
        v as u8
    }
}

/// Конвертирует тайл 32x16 из BGRA8 в планарный YCoCg 4:4:4 внутри `scratch.raw_pack`.
/// Возвращает число внутренних пикселей, отличающихся и от левого, и от верхнего соседа
/// (дешёвая эвристика для пропуска заведомо несжимаемого 4:4:4 прохода на фото).
pub fn bgra_tile_to_ycocg_444(
    frame_bgra: &[u8],
    stride_bytes: usize,
    tile_x: usize,
    tile_y: usize,
    scratch: &mut TileScratch,
) -> u16 {
    let (y_dst, co_dst, cg_dst) = scratch.planes_444_mut();
    let base_y = tile_y * TILE_H;
    let base_x_bytes = tile_x * TILE_W * 4;

    let mut prev_row_px = [0u32; TILE_W];
    let mut novel: u16 = 0;

    for row in 0..TILE_H {
        let src_off = (base_y + row) * stride_bytes + base_x_bytes;
        let src_row = &frame_bgra[src_off..src_off + TILE_W * 4];
        let dst_row = row * TILE_W;
        let mut left_px = 0u32;

        for col in 0..TILE_W {
            let p = col * 4;
            let b = src_row[p];
            let g = src_row[p + 1];
            let r = src_row[p + 2];

            let px = u32::from_ne_bytes([b, g, r, 0]);
            if row > 0 && col > 0 && px != left_px && px != prev_row_px[col] {
                novel += 1;
            }
            left_px = px;
            prev_row_px[col] = px;

            let (y, co, cg) = bgr_to_ycocg(b, g, r);
            y_dst[dst_row + col] = y;
            co_dst[dst_row + col] = co;
            cg_dst[dst_row + col] = cg;
        }
    }

    novel
}

/// Превращает 4:4:4 (32x16) в 4:2:0 на месте внутри `scratch.raw_pack`:
/// Y: [0..512], Co_420: [512..640], Cg_420: [640..768].
pub fn downsample_444_to_420_in_place(scratch: &mut TileScratch) {
    let (_, chroma) = scratch.raw_pack.split_at_mut(TILE_PIXELS);
    let (co_plane, cg_src) = chroma.split_at_mut(TILE_PIXELS);

    for cy in 0..TILE_CHROMA_H {
        let r0 = (cy * 2) * TILE_W;
        let r1 = r0 + TILE_W;
        let dst_row = cy * TILE_CHROMA_W;
        for cx in 0..TILE_CHROMA_W {
            let x0 = cx * 2;
            let sum = co_plane[r0 + x0] as u16
                + co_plane[r0 + x0 + 1] as u16
                + co_plane[r1 + x0] as u16
                + co_plane[r1 + x0 + 1] as u16;
            co_plane[dst_row + cx] = ((sum + 2) >> 2) as u8;
        }
    }

    let cg_dst = &mut co_plane[TILE_CHROMA_PIXELS..TILE_CHROMA_PIXELS * 2];
    for cy in 0..TILE_CHROMA_H {
        let r0 = (cy * 2) * TILE_W;
        let r1 = r0 + TILE_W;
        let dst_row = cy * TILE_CHROMA_W;
        for cx in 0..TILE_CHROMA_W {
            let x0 = cx * 2;
            let sum = cg_src[r0 + x0] as u16
                + cg_src[r0 + x0 + 1] as u16
                + cg_src[r1 + x0] as u16
                + cg_src[r1 + x0 + 1] as u16;
            cg_dst[dst_row + cx] = ((sum + 2) >> 2) as u8;
        }
    }
}

/// Упаковывает 4:2:0 тайл (768 Б) в 448 Б: Y по 5 бит (320 Б), Co и Cg по 4 бита (64 + 64 Б).
pub fn pack_y5co4cg4_420(
    src_420: &[u8; TILE_RAW_420_BYTES],
    dst_packed: &mut [u8; TILE_PACKED_420_BYTES],
) {
    // Y: 512 отсчётов -> 64 группы по 8 -> 64 * 5 = 320 Б.
    for g in 0..(TILE_PIXELS / 8) {
        let s = g * 8;
        let mut bits: u64 = 0;
        for k in 0..8 {
            let q = ((src_420[s + k] as u16 * 31 + 127) / 255) as u64;
            bits |= q << (k * 5);
        }
        let b = bits.to_le_bytes();
        dst_packed[g * 5..g * 5 + 5].copy_from_slice(&b[..5]);
    }

    // Co (128 -> 64 Б) и Cg (128 -> 64 Б): по 2 отсчёта на байт.
    for i in 0..(TILE_PACKED_CHROMA_BYTES * 2) {
        let s = TILE_PIXELS + i * 2;
        let qa = src_420[s].saturating_add(8) >> 4;
        let qb = src_420[s + 1].saturating_add(8) >> 4;
        dst_packed[TILE_PACKED_Y_BYTES + i] = qa | (qb << 4);
    }
}

/// Распаковывает 448 Б `Packed420` обратно в 768 Б 4:2:0 без LZ4.
pub fn unpack_y5co4cg4_420(
    src_packed: &[u8; TILE_PACKED_420_BYTES],
    dst_420: &mut [u8; TILE_RAW_420_BYTES],
) {
    for g in 0..(TILE_PIXELS / 8) {
        let mut b = [0u8; 8];
        b[..5].copy_from_slice(&src_packed[g * 5..g * 5 + 5]);
        let bits = u64::from_le_bytes(b);
        let d = g * 8;
        for k in 0..8 {
            let q = ((bits >> (k * 5)) & 0x1F) as u8;
            dst_420[d + k] = (q << 3) | (q >> 2);
        }
    }

    for i in 0..(TILE_PACKED_CHROMA_BYTES * 2) {
        let byte = src_packed[TILE_PACKED_Y_BYTES + i];
        let d = TILE_PIXELS + i * 2;
        // Сдвиг << 4 сохраняет нейтральный серый (8 << 4 == 128) без сдвига оттенка.
        dst_420[d] = (byte & 0x0F) << 4;
        dst_420[d + 1] = (byte >> 4) << 4;
    }
}

pub fn blit_444_to_planes(
    scratch: &TileScratch,
    dst_y: &mut [u8],
    dst_co: &mut [u8],
    dst_cg: &mut [u8],
    dst_stride: usize,
    origin_offset: usize,
) {
    let (sy, sco, scg) = scratch.planes_444();
    for row in 0..TILE_H {
        let s = row * TILE_W;
        let d = origin_offset + row * dst_stride;
        dst_y[d..d + TILE_W].copy_from_slice(&sy[s..s + TILE_W]);
        dst_co[d..d + TILE_W].copy_from_slice(&sco[s..s + TILE_W]);
        dst_cg[d..d + TILE_W].copy_from_slice(&scg[s..s + TILE_W]);
    }
}

/// Записывает 4:2:0 (из `scratch.raw_pack` или напрямую из сетевого `Raw420` среза) в 4:4:4 теневой буфер.
pub fn blit_420_slice_to_planes(
    raw_420: &[u8],
    dst_y: &mut [u8],
    dst_co: &mut [u8],
    dst_cg: &mut [u8],
    dst_stride: usize,
    origin_offset: usize,
) {
    debug_assert_eq!(raw_420.len(), TILE_RAW_420_BYTES);
    let sy = &raw_420[..TILE_PIXELS];
    let sco = &raw_420[TILE_PIXELS..TILE_PIXELS + TILE_CHROMA_PIXELS];
    let scg = &raw_420[TILE_PIXELS + TILE_CHROMA_PIXELS..TILE_RAW_420_BYTES];

    for row in 0..TILE_H {
        let s = row * TILE_W;
        let d = origin_offset + row * dst_stride;
        dst_y[d..d + TILE_W].copy_from_slice(&sy[s..s + TILE_W]);
    }

    for cy in 0..TILE_CHROMA_H {
        let s_row = cy * TILE_CHROMA_W;
        let d0 = origin_offset + (cy * 2) * dst_stride;
        let d1 = d0 + dst_stride;

        for cx in 0..TILE_CHROMA_W {
            let co = sco[s_row + cx];
            let cg = scg[s_row + cx];
            let x0 = cx * 2;

            dst_co[d0 + x0] = co;
            dst_co[d0 + x0 + 1] = co;
            dst_co[d1 + x0] = co;
            dst_co[d1 + x0 + 1] = co;

            dst_cg[d0 + x0] = cg;
            dst_cg[d0 + x0 + 1] = cg;
            dst_cg[d1 + x0] = cg;
            dst_cg[d1 + x0 + 1] = cg;
        }
    }
}
