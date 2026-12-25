use std::env;
use std::path::Path;
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};

use image::{ImageBuffer, Rgba};
use lz4_flex::block::{CompressTable, compress_into_with_table, decompress_into};

const TILE_W: usize = 32;
const MAX_PAYLOAD: usize = 1026; // min(1050 - 24, 1100)
const WIRE_HEADER_BYTES: usize = 20; // 16B DatagramHeader + 4B TileSubheader
const CHROMA_BIAS: i32 = 128;

const RAW_32_444: usize = 32 * 32 * 3; // 3072
const RAW_32_420: usize = 32 * 32 + 16 * 16 * 2; // 1536
const PACKED_32_Y5CO4CG4: usize = 640 + 128 + 128; // 896

const RAW_16_444: usize = 32 * 16 * 3; // 1536
const RAW_16_420: usize = 32 * 16 + 16 * 8 * 2; // 768
const COMPRESSED_SCRATCH: usize = 4096;

// Порог быстрого пропуска 4:4:4 по числу пикселей, отличающихся и от левого, и от верхнего соседа.
const FAST_SKIP_32: u16 = 760; // из 961 (~79%)
const FAST_SKIP_16: u16 = 410; // из 465 (~88%, т.к. для 32x16 4:4:4 нужно сжатие всего 1.5x)

const MT_ITERS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    Baseline32,
    V1aQuantPack32,
    V1bDeltaQuantPack32,
    V2Tile32x16,
}

impl Variant {
    const ALL: [Self; 4] = [
        Self::Baseline32,
        Self::V1aQuantPack32,
        Self::V1bDeltaQuantPack32,
        Self::V2Tile32x16,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::Baseline32 => "baseline_32x32",
            Self::V1aQuantPack32 => "v1a_32x32_quant_pack",
            Self::V1bDeltaQuantPack32 => "v1b_32x32_delta_qp",
            Self::V2Tile32x16 => "v2_32x16_raw_fallback",
        }
    }

    const fn tile_h(self) -> usize {
        match self {
            Self::V2Tile32x16 => 16,
            _ => 32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TileMode {
    Sub444,
    Sub420,
    Quant420,
    PackedOrRaw,
    ExceedsMtu420,
}

struct AbScratch {
    raw_pack: [u8; RAW_32_444],
    quant_buf: [u8; RAW_32_420],
    delta_buf: [u8; RAW_32_444],
    compressed: [u8; COMPRESSED_SCRATCH],
    lz4_table: CompressTable,
}

impl AbScratch {
    fn new_boxed() -> Box<Self> {
        Box::new(Self {
            raw_pack: [0u8; RAW_32_444],
            quant_buf: [0u8; RAW_32_420],
            delta_buf: [0u8; RAW_32_444],
            compressed: [0u8; COMPRESSED_SCRATCH],
            lz4_table: CompressTable::small(),
        })
    }
}

struct ShadowPlanes {
    padded_w: usize,
    padded_h: usize,
    y: Vec<u8>,
    co: Vec<u8>,
    cg: Vec<u8>,
}

impl ShadowPlanes {
    fn new(padded_w: usize, padded_h: usize) -> Self {
        let len = padded_w * padded_h;
        Self {
            padded_w,
            padded_h,
            y: vec![0u8; len],
            co: vec![128u8; len],
            cg: vec![128u8; len],
        }
    }
}

#[inline(always)]
const fn align_up(v: usize, align: usize) -> usize {
    (v + (align - 1)) & !(align - 1)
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

#[inline(always)]
const fn bgr_to_ycocg(b: u8, g: u8, r: u8) -> (u8, u8, u8) {
    let b = b as i32;
    let g = g as i32;
    let r = r as i32;

    let co_s = (r - b) >> 1;
    let t = (r + b) >> 1;
    let cg_s = (g - t) >> 1;
    let y = (g + t) >> 1;

    (
        y as u8,
        (co_s + CHROMA_BIAS) as u8,
        (cg_s + CHROMA_BIAS) as u8,
    )
}

#[inline(always)]
const fn ycocg_to_bgr(y: u8, co: u8, cg: u8) -> (u8, u8, u8) {
    let y = y as i32;
    let co_s = co as i32 - CHROMA_BIAS;
    let cg_s = cg as i32 - CHROMA_BIAS;

    let t = y - cg_s;
    let g = clamp_u8(y + cg_s);
    let r = clamp_u8(t + co_s);
    let b = clamp_u8(t - co_s);
    (b, g, r)
}

fn pad_bgra(src: &[u8], w: usize, h: usize, tile_h: usize) -> (Vec<u8>, usize, usize) {
    let pw = align_up(w, TILE_W);
    let ph = align_up(h, tile_h);
    let src_stride = w * 4;
    let dst_stride = pw * 4;
    let mut dst = vec![0u8; ph * dst_stride];

    for y in 0..h {
        let s_off = y * src_stride;
        let d_off = y * dst_stride;
        dst[d_off..d_off + src_stride].copy_from_slice(&src[s_off..s_off + src_stride]);
        if pw > w {
            let last_px: [u8; 4] = dst[d_off + src_stride - 4..d_off + src_stride]
                .try_into()
                .unwrap();
            for x in w..pw {
                let p = d_off + x * 4;
                dst[p..p + 4].copy_from_slice(&last_px);
            }
        }
    }
    if ph > h {
        let last_row = (h - 1) * dst_stride;
        for y in h..ph {
            dst.copy_within(last_row..last_row + dst_stride, y * dst_stride);
        }
    }

    (dst, pw, ph)
}

/// Конвертирует тайл 32 x tile_h из BGRA в планарный YCoCg 4:4:4 внутри `raw_pack`
/// и возвращает число «сложных» пикселей (отличающихся и от левого, и от верхнего соседа).
fn bgra_tile_to_ycocg_444(
    frame_bgra: &[u8],
    stride: usize,
    tx: usize,
    ty: usize,
    tile_h: usize,
    raw_pack: &mut [u8],
) -> u16 {
    let pixels = TILE_W * tile_h;
    let (y_dst, rest) = raw_pack[..pixels * 3].split_at_mut(pixels);
    let (co_dst, cg_dst) = rest.split_at_mut(pixels);

    let base_y = ty * tile_h;
    let base_x = tx * TILE_W * 4;
    let mut prev_row_px = [0u32; TILE_W];
    let mut novel: u16 = 0;

    for row in 0..tile_h {
        let src_off = (base_y + row) * stride + base_x;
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

/// На месте превращает 4:4:4 (32 x tile_h) в 4:2:0 внутри `raw_pack`.
fn downsample_444_to_420_in_place(raw_pack: &mut [u8], tile_h: usize) {
    let pixels = TILE_W * tile_h;
    let cw = TILE_W / 2;
    let ch = tile_h / 2;
    let c_pixels = cw * ch;

    let (_, chroma) = raw_pack[..pixels * 3].split_at_mut(pixels);
    let (co_plane, cg_src) = chroma.split_at_mut(pixels);

    for cy in 0..ch {
        let r0 = (cy * 2) * TILE_W;
        let r1 = r0 + TILE_W;
        let dst_row = cy * cw;
        for cx in 0..cw {
            let x0 = cx * 2;
            let sum = co_plane[r0 + x0] as u16
                + co_plane[r0 + x0 + 1] as u16
                + co_plane[r1 + x0] as u16
                + co_plane[r1 + x0 + 1] as u16;
            co_plane[dst_row + cx] = ((sum + 2) >> 2) as u8;
        }
    }

    let cg_dst = &mut co_plane[c_pixels..c_pixels * 2];
    for cy in 0..ch {
        let r0 = (cy * 2) * TILE_W;
        let r1 = r0 + TILE_W;
        let dst_row = cy * cw;
        for cx in 0..cw {
            let x0 = cx * 2;
            let sum = cg_src[r0 + x0] as u16
                + cg_src[r0 + x0 + 1] as u16
                + cg_src[r1 + x0] as u16
                + cg_src[r1 + x0 + 1] as u16;
            cg_dst[dst_row + cx] = ((sum + 2) >> 2) as u8;
        }
    }
}

/// Мягкая квантизация 4:2:0 (32x32): Y -> 6 бит (шаг 4), Co/Cg -> 5 бит (шаг 8, нейтральный 128 точен).
fn quantize_420_32(src: &[u8], dst: &mut [u8]) {
    for i in 0..1024 {
        dst[i] = src[i].saturating_add(2) & !0x03;
    }
    for i in 1024..RAW_32_420 {
        dst[i] = src[i].saturating_add(4) & !0x07;
    }
}

/// Битовая упаковка 32x32 4:2:0 в ровно 896 Б (Y=5 бит, Co=4 бита, Cg=4 бита).
fn pack_y5co4cg4_32(src_420: &[u8], dst: &mut [u8]) {
    // Y: 1024 отсчёта -> 128 групп по 8 отсчётов -> 128 * 5 = 640 Б.
    for g in 0..128 {
        let s = g * 8;
        let mut bits: u64 = 0;
        for k in 0..8 {
            let q = (src_420[s + k].saturating_add(4) >> 3) as u64;
            bits |= q << (k * 5);
        }
        let b = bits.to_le_bytes();
        dst[g * 5..g * 5 + 5].copy_from_slice(&b[..5]);
    }
    // Co (256 -> 128 Б) и Cg (256 -> 128 Б): 2 отсчёта на байт.
    for i in 0..256 {
        let s = 1024 + i * 2;
        let qa = src_420[s].saturating_add(8) >> 4;
        let qb = src_420[s + 1].saturating_add(8) >> 4;
        dst[640 + i] = qa | (qb << 4);
    }
}

fn unpack_y5co4cg4_32(src_packed: &[u8], dst_420: &mut [u8]) {
    for g in 0..128 {
        let mut b = [0u8; 8];
        b[..5].copy_from_slice(&src_packed[g * 5..g * 5 + 5]);
        let bits = u64::from_le_bytes(b);
        let d = g * 8;
        for k in 0..8 {
            let q = ((bits >> (k * 5)) & 0x1F) as u8;
            dst_420[d + k] = (q << 3) | (q >> 2);
        }
    }
    for i in 0..256 {
        let byte = src_packed[640 + i];
        let qa = byte & 0x0F;
        let qb = byte >> 4;
        let d = 1024 + i * 2;
        // Сдвиг << 4 сохраняет нейтральный серый (8 << 4 == 128) без цветового сдвига.
        dst_420[d] = qa << 4;
        dst_420[d + 1] = qb << 4;
    }
}

#[inline(always)]
fn sub_delta_plane(src: &[u8], dst: &mut [u8], w: usize, h: usize) {
    for row in 0..h {
        let off = row * w;
        dst[off] = src[off];
        for x in 1..w {
            dst[off + x] = src[off + x].wrapping_sub(src[off + x - 1]);
        }
    }
}

#[inline(always)]
fn undo_sub_delta_plane(src: &[u8], dst: &mut [u8], w: usize, h: usize) {
    for row in 0..h {
        let off = row * w;
        let mut acc = src[off];
        dst[off] = acc;
        for x in 1..w {
            acc = acc.wrapping_add(src[off + x]);
            dst[off + x] = acc;
        }
    }
}

fn sub_delta_444_32(src: &[u8], dst: &mut [u8]) {
    sub_delta_plane(&src[0..1024], &mut dst[0..1024], 32, 32);
    sub_delta_plane(&src[1024..2048], &mut dst[1024..2048], 32, 32);
    sub_delta_plane(&src[2048..3072], &mut dst[2048..3072], 32, 32);
}

fn undo_sub_delta_444_32(src: &[u8], dst: &mut [u8]) {
    undo_sub_delta_plane(&src[0..1024], &mut dst[0..1024], 32, 32);
    undo_sub_delta_plane(&src[1024..2048], &mut dst[1024..2048], 32, 32);
    undo_sub_delta_plane(&src[2048..3072], &mut dst[2048..3072], 32, 32);
}

fn sub_delta_420_32(src: &[u8], dst: &mut [u8]) {
    sub_delta_plane(&src[0..1024], &mut dst[0..1024], 32, 32);
    sub_delta_plane(&src[1024..1280], &mut dst[1024..1280], 16, 16);
    sub_delta_plane(&src[1280..1536], &mut dst[1280..1536], 16, 16);
}

fn undo_sub_delta_420_32(src: &[u8], dst: &mut [u8]) {
    undo_sub_delta_plane(&src[0..1024], &mut dst[0..1024], 32, 32);
    undo_sub_delta_plane(&src[1024..1280], &mut dst[1024..1280], 16, 16);
    undo_sub_delta_plane(&src[1280..1536], &mut dst[1280..1536], 16, 16);
}

fn encode_tile(
    variant: Variant,
    padded: &[u8],
    stride: usize,
    tx: usize,
    ty: usize,
    scratch: &mut AbScratch,
) -> (TileMode, usize) {
    match variant {
        Variant::Baseline32 => {
            let _ = bgra_tile_to_ycocg_444(padded, stride, tx, ty, 32, &mut scratch.raw_pack);
            if let Ok(len) = compress_into_with_table(
                &scratch.raw_pack[..RAW_32_444],
                &mut scratch.compressed,
                &mut scratch.lz4_table,
            ) && len <= MAX_PAYLOAD
            {
                return (TileMode::Sub444, len);
            }
            downsample_444_to_420_in_place(&mut scratch.raw_pack, 32);
            let len = compress_into_with_table(
                &scratch.raw_pack[..RAW_32_420],
                &mut scratch.compressed,
                &mut scratch.lz4_table,
            )
            .unwrap();
            if len <= MAX_PAYLOAD {
                (TileMode::Sub420, len)
            } else {
                (TileMode::ExceedsMtu420, len)
            }
        }
        Variant::V1aQuantPack32 | Variant::V1bDeltaQuantPack32 => {
            let use_delta = variant == Variant::V1bDeltaQuantPack32;
            let novel = bgra_tile_to_ycocg_444(padded, stride, tx, ty, 32, &mut scratch.raw_pack);

            if novel <= FAST_SKIP_32 {
                let res = if use_delta {
                    sub_delta_444_32(&scratch.raw_pack, &mut scratch.delta_buf);
                    compress_into_with_table(
                        &scratch.delta_buf[..RAW_32_444],
                        &mut scratch.compressed,
                        &mut scratch.lz4_table,
                    )
                } else {
                    compress_into_with_table(
                        &scratch.raw_pack[..RAW_32_444],
                        &mut scratch.compressed,
                        &mut scratch.lz4_table,
                    )
                };
                if let Ok(len) = res
                    && len <= MAX_PAYLOAD
                {
                    return (TileMode::Sub444, len);
                }
            }

            downsample_444_to_420_in_place(&mut scratch.raw_pack, 32);

            let res_420 = if use_delta {
                sub_delta_420_32(&scratch.raw_pack, &mut scratch.delta_buf);
                compress_into_with_table(
                    &scratch.delta_buf[..RAW_32_420],
                    &mut scratch.compressed,
                    &mut scratch.lz4_table,
                )
            } else {
                compress_into_with_table(
                    &scratch.raw_pack[..RAW_32_420],
                    &mut scratch.compressed,
                    &mut scratch.lz4_table,
                )
            };
            if let Ok(len) = res_420
                && len <= MAX_PAYLOAD
            {
                return (TileMode::Sub420, len);
            }

            // 3-й уровень: мягкая квантизация 4:2:0 (Y6 Co5 Cg5) + LZ4.
            quantize_420_32(&scratch.raw_pack[..RAW_32_420], &mut scratch.quant_buf);
            let res_q = if use_delta {
                sub_delta_420_32(&scratch.quant_buf, &mut scratch.delta_buf);
                compress_into_with_table(
                    &scratch.delta_buf[..RAW_32_420],
                    &mut scratch.compressed,
                    &mut scratch.lz4_table,
                )
            } else {
                compress_into_with_table(
                    &scratch.quant_buf[..RAW_32_420],
                    &mut scratch.compressed,
                    &mut scratch.lz4_table,
                )
            };
            if let Ok(len) = res_q
                && len <= MAX_PAYLOAD
            {
                return (TileMode::Quant420, len);
            }

            // 4-й уровень (железный потолок): битовая упаковка Y5Co4Cg4 = ровно 896 Б.
            pack_y5co4cg4_32(
                &scratch.raw_pack[..RAW_32_420],
                &mut scratch.compressed[..PACKED_32_Y5CO4CG4],
            );
            (TileMode::PackedOrRaw, PACKED_32_Y5CO4CG4)
        }
        Variant::V2Tile32x16 => {
            let novel = bgra_tile_to_ycocg_444(padded, stride, tx, ty, 16, &mut scratch.raw_pack);
            if novel <= FAST_SKIP_16 {
                if let Ok(len) = compress_into_with_table(
                    &scratch.raw_pack[..RAW_16_444],
                    &mut scratch.compressed,
                    &mut scratch.lz4_table,
                ) && len <= MAX_PAYLOAD
                {
                    return (TileMode::Sub444, len);
                }
            }

            downsample_444_to_420_in_place(&mut scratch.raw_pack, 16);
            if let Ok(len) = compress_into_with_table(
                &scratch.raw_pack[..RAW_16_420],
                &mut scratch.compressed,
                &mut scratch.lz4_table,
            ) && len < RAW_16_420
                && len <= MAX_PAYLOAD
            {
                return (TileMode::Sub420, len);
            }

            // Сырой 4:2:0 (768 Б) всегда меньше MTU 1026 Б и не требует LZ4 на декоде.
            scratch.compressed[..RAW_16_420].copy_from_slice(&scratch.raw_pack[..RAW_16_420]);
            (TileMode::PackedOrRaw, RAW_16_420)
        }
    }
}

fn blit_444(raw: &[u8], tile_h: usize, tx: usize, ty: usize, shadow: &mut ShadowPlanes) {
    let pixels = TILE_W * tile_h;
    let sy = &raw[0..pixels];
    let sco = &raw[pixels..pixels * 2];
    let scg = &raw[pixels * 2..pixels * 3];
    let stride = shadow.padded_w;
    let origin = (ty * tile_h) * stride + tx * TILE_W;

    for row in 0..tile_h {
        let s = row * TILE_W;
        let d = origin + row * stride;
        shadow.y[d..d + TILE_W].copy_from_slice(&sy[s..s + TILE_W]);
        shadow.co[d..d + TILE_W].copy_from_slice(&sco[s..s + TILE_W]);
        shadow.cg[d..d + TILE_W].copy_from_slice(&scg[s..s + TILE_W]);
    }
}

fn blit_420_upscale(raw: &[u8], tile_h: usize, tx: usize, ty: usize, shadow: &mut ShadowPlanes) {
    let pixels = TILE_W * tile_h;
    let cw = TILE_W / 2;
    let ch = tile_h / 2;
    let c_pixels = cw * ch;

    let sy = &raw[0..pixels];
    let sco = &raw[pixels..pixels + c_pixels];
    let scg = &raw[pixels + c_pixels..pixels + c_pixels * 2];
    let stride = shadow.padded_w;
    let origin = (ty * tile_h) * stride + tx * TILE_W;

    for row in 0..tile_h {
        let s = row * TILE_W;
        let d = origin + row * stride;
        shadow.y[d..d + TILE_W].copy_from_slice(&sy[s..s + TILE_W]);
    }
    for cy in 0..ch {
        let s_row = cy * cw;
        let d0 = origin + (cy * 2) * stride;
        let d1 = d0 + stride;
        for cx in 0..cw {
            let co = sco[s_row + cx];
            let cg = scg[s_row + cx];
            let x0 = cx * 2;
            shadow.co[d0 + x0] = co;
            shadow.co[d0 + x0 + 1] = co;
            shadow.co[d1 + x0] = co;
            shadow.co[d1 + x0 + 1] = co;
            shadow.cg[d0 + x0] = cg;
            shadow.cg[d0 + x0 + 1] = cg;
            shadow.cg[d1 + x0] = cg;
            shadow.cg[d1 + x0 + 1] = cg;
        }
    }
}

fn decode_tile(
    variant: Variant,
    mode: TileMode,
    payload: &[u8],
    tx: usize,
    ty: usize,
    shadow: &mut ShadowPlanes,
    scratch: &mut AbScratch,
) {
    let tile_h = variant.tile_h();
    match (variant, mode) {
        (Variant::V1bDeltaQuantPack32, TileMode::Sub444) => {
            decompress_into(payload, &mut scratch.delta_buf[..RAW_32_444]).unwrap();
            undo_sub_delta_444_32(&scratch.delta_buf, &mut scratch.raw_pack);
            blit_444(&scratch.raw_pack, 32, tx, ty, shadow);
        }
        (Variant::V1bDeltaQuantPack32, TileMode::Sub420 | TileMode::Quant420) => {
            decompress_into(payload, &mut scratch.delta_buf[..RAW_32_420]).unwrap();
            undo_sub_delta_420_32(&scratch.delta_buf, &mut scratch.raw_pack);
            blit_420_upscale(&scratch.raw_pack, 32, tx, ty, shadow);
        }
        (Variant::V1aQuantPack32 | Variant::V1bDeltaQuantPack32, TileMode::PackedOrRaw) => {
            unpack_y5co4cg4_32(payload, &mut scratch.raw_pack[..RAW_32_420]);
            blit_420_upscale(&scratch.raw_pack, 32, tx, ty, shadow);
        }
        (Variant::V2Tile32x16, TileMode::Sub444) => {
            decompress_into(payload, &mut scratch.raw_pack[..RAW_16_444]).unwrap();
            blit_444(&scratch.raw_pack, 16, tx, ty, shadow);
        }
        (Variant::V2Tile32x16, TileMode::Sub420) => {
            decompress_into(payload, &mut scratch.raw_pack[..RAW_16_420]).unwrap();
            blit_420_upscale(&scratch.raw_pack, 16, tx, ty, shadow);
        }
        (Variant::V2Tile32x16, TileMode::PackedOrRaw) => {
            blit_420_upscale(payload, 16, tx, ty, shadow);
        }
        (_, TileMode::Sub444) => {
            decompress_into(payload, &mut scratch.raw_pack[..RAW_32_444]).unwrap();
            blit_444(&scratch.raw_pack, tile_h, tx, ty, shadow);
        }
        (_, TileMode::Sub420 | TileMode::Quant420 | TileMode::ExceedsMtu420) => {
            decompress_into(payload, &mut scratch.raw_pack[..RAW_32_420]).unwrap();
            blit_420_upscale(&scratch.raw_pack, tile_h, tx, ty, shadow);
        }
        (Variant::Baseline32, TileMode::PackedOrRaw) => unreachable!(),
    }
}

/// Замеряет многопоточное кодирование полного кадра (переиспользуемые потоки через Barrier).
fn bench_mt_encode(
    variant: Variant,
    padded: &[u8],
    stride: usize,
    tiles_x: usize,
    tiles_y: usize,
    num_threads: usize,
) -> Duration {
    let total = tiles_x * tiles_y;
    let start_b = Barrier::new(num_threads);
    let end_b = Barrier::new(num_threads);

    thread::scope(|s| {
        let start_b = &start_b;
        let end_b = &end_b;

        for tid in 1..num_threads {
            s.spawn(move || {
                let mut scratch = AbScratch::new_boxed();
                let chunk_start = (total * tid) / num_threads;
                let chunk_end = (total * (tid + 1)) / num_threads;
                let mut sink = 0usize;

                for _ in 0..MT_ITERS {
                    start_b.wait();
                    for idx in chunk_start..chunk_end {
                        let tx = idx % tiles_x;
                        let ty = idx / tiles_x;
                        let (_, len) = encode_tile(variant, padded, stride, tx, ty, &mut scratch);
                        sink = sink.wrapping_add(len);
                    }
                    end_b.wait();
                }
                std::hint::black_box(sink);
            });
        }

        let mut scratch = AbScratch::new_boxed();
        let chunk_end = total / num_threads;
        let mut best = Duration::MAX;
        let mut sink = 0usize;

        for _ in 0..MT_ITERS {
            start_b.wait();
            let t0 = Instant::now();
            for idx in 0..chunk_end {
                let tx = idx % tiles_x;
                let ty = idx / tiles_x;
                let (_, len) = encode_tile(variant, padded, stride, tx, ty, &mut scratch);
                sink = sink.wrapping_add(len);
            }
            end_b.wait();
            let dt = t0.elapsed();
            if dt < best {
                best = dt;
            }
        }
        std::hint::black_box(sink);
        best
    })
}

fn run_variant(
    variant: Variant,
    bgra: &[u8],
    w: usize,
    h: usize,
    num_threads: usize,
    save_prefix: Option<&str>,
) {
    let tile_h = variant.tile_h();
    let (padded, pw, ph) = pad_bgra(bgra, w, h, tile_h);
    let stride = pw * 4;
    let tiles_x = pw / TILE_W;
    let tiles_y = ph / tile_h;
    let total = tiles_x * tiles_y;

    let mut enc_scratch = AbScratch::new_boxed();
    let mut dec_scratch = AbScratch::new_boxed();
    let mut shadow = ShadowPlanes::new(pw, ph);

    let mut sizes = Vec::with_capacity(total);
    let mut c_444 = 0usize;
    let mut c_420 = 0usize;
    let mut c_q420 = 0usize;
    let mut c_pack_raw = 0usize;
    let mut c_exceeds = 0usize;
    let mut payload_bytes = 0usize;
    let mut enc_time = Duration::ZERO;
    let mut dec_time = Duration::ZERO;

    for ty in 0..tiles_y {
        for tx in 0..tiles_x {
            let t_enc = Instant::now();
            let (mode, len) = encode_tile(variant, &padded, stride, tx, ty, &mut enc_scratch);
            enc_time += t_enc.elapsed();

            match mode {
                TileMode::Sub444 => c_444 += 1,
                TileMode::Sub420 => c_420 += 1,
                TileMode::Quant420 => c_q420 += 1,
                TileMode::PackedOrRaw => c_pack_raw += 1,
                TileMode::ExceedsMtu420 => c_exceeds += 1,
            }
            sizes.push(len);
            payload_bytes += len;

            let t_dec = Instant::now();
            decode_tile(
                variant,
                mode,
                &enc_scratch.compressed[..len],
                tx,
                ty,
                &mut shadow,
                &mut dec_scratch,
            );
            dec_time += t_dec.elapsed();
        }
    }

    let enc_mt = bench_mt_encode(variant, &padded, stride, tiles_x, tiles_y, num_threads);

    sizes.sort_unstable();
    let p50 = sizes[total / 2];
    let p95 = sizes[(total * 95) / 100];
    let max = *sizes.last().unwrap();

    // PSNR и max_err по активной области (w x h).
    let mut sum_sq: u64 = 0;
    let mut max_err: u8 = 0;
    for y in 0..h {
        let s_row = y * w * 4;
        let p_row = y * pw;
        for x in 0..w {
            let (db_b, db_g, db_r) = ycocg_to_bgr(
                shadow.y[p_row + x],
                shadow.co[p_row + x],
                shadow.cg[p_row + x],
            );
            let off = s_row + x * 4;
            let eb = bgra[off].abs_diff(db_b);
            let eg = bgra[off + 1].abs_diff(db_g);
            let er = bgra[off + 2].abs_diff(db_r);
            sum_sq += (eb as u64).pow(2) + (eg as u64).pow(2) + (er as u64).pow(2);
            max_err = max_err.max(eb).max(eg).max(er);
        }
    }
    let mse = sum_sq as f64 / (w as f64 * h as f64 * 3.0);
    let psnr = if mse == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0_f64 * 255.0 / mse).log10()
    };

    let wire_kb = (payload_bytes + total * WIRE_HEADER_BYTES) as f64 / 1024.0;
    let pct = |c: usize| c as f64 * 100.0 / total as f64;

    println!(
        "{:<22} | {:5.1}/{:5.1}/{:5.1}/{:5.1}/{:5.1}% | {:4}/{:4}/{:4} | {:7.1} KB | {:5.2}/{:5.2}/{:5.2} ms | {:5.2} dB (max {:3})",
        variant.name(),
        pct(c_444),
        pct(c_420),
        pct(c_q420),
        pct(c_pack_raw),
        pct(c_exceeds),
        p50,
        p95,
        max,
        wire_kb,
        enc_time.as_secs_f64() * 1000.0,
        enc_mt.as_secs_f64() * 1000.0,
        dec_time.as_secs_f64() * 1000.0,
        psnr,
        max_err,
    );

    if let Some(prefix) = save_prefix {
        let out_name = format!("ab_{prefix}_{}.png", variant.name());
        let img = ImageBuffer::<Rgba<u8>, _>::from_fn(w as u32, h as u32, |x, y| {
            let p = (y as usize) * pw + (x as usize);
            let (b, g, r) = ycocg_to_bgr(shadow.y[p], shadow.co[p], shadow.cg[p]);
            Rgba([r, g, b, 255])
        });
        img.save(&out_name).expect("save preview PNG");
    }
}

fn run_image(name: &str, bgra: &[u8], w: usize, h: usize, num_threads: usize, save: bool) {
    println!("\n=== {name} ({w}x{h}, MTU={MAX_PAYLOAD} B, MT={num_threads} threads) ===");
    println!(
        "{:<22} | {:^35} | {:^14} | {:^10} | {:^20} | {:^18}",
        "variant",
        "444 / 420 / Q420 / Pck|R / >MTU",
        "p50/p95/max",
        "wire frame",
        "enc1 / encMT / dec1",
        "PSNR (max_err)",
    );
    println!("{}", "-".repeat(132));

    let prefix = if save {
        Some(
            Path::new(name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("frame"),
        )
    } else {
        None
    };

    for variant in Variant::ALL {
        run_variant(variant, bgra, w, h, num_threads, prefix);
    }
}

fn main() {
    let num_threads = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    let mut save = false;
    let mut paths = Vec::new();
    for arg in env::args().skip(1) {
        if arg == "--save" {
            save = true;
        } else {
            paths.push(arg);
        }
    }

    if !paths.is_empty() {
        for path in paths {
            let img = image::open(&path).expect("open image").to_rgba8();
            let (w, h) = img.dimensions();
            let mut bgra = Vec::with_capacity((w * h * 4) as usize);
            for px in img.pixels() {
                bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
            run_image(&path, &bgra, w as usize, h as usize, num_threads, save);
        }
        return;
    }

    // Без аргументов — синтетический белый шум 1080p (worst-case).
    let (w, h) = (1920usize, 1080usize);
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut noise = vec![0u8; w * h * 4];
    for chunk in noise.chunks_exact_mut(4) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        chunk[0] = state as u8;
        chunk[1] = (state >> 8) as u8;
        chunk[2] = (state >> 16) as u8;
        chunk[3] = 255;
    }
    run_image("white_noise_1080p", &noise, w, h, num_threads, save);
}
