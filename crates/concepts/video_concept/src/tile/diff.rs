use crate::consts::{TILE_H, TILE_W};
use crate::tile::{TileDirtyMask, TileGrid};
use crate::types::{Pixels, Stride, TileIndex};

const TILE_ROW_BGRA_BYTES: usize = TILE_W * 4; // 128 байт — удобно автовекторизуется

pub fn copy_bgra_padded(
    src: &[u8],
    width: Pixels,
    height: Pixels,
    src_stride: Stride,
    dst: &mut [u8],
    dst_stride: Stride,
    grid: TileGrid,
) {
    let w = width.as_usize();
    let h = height.as_usize();
    let pw = grid.padded_width.as_usize();
    let ph = grid.padded_height.as_usize();
    let s_stride = src_stride.as_usize();
    let d_stride = dst_stride.as_usize();

    assert!(w > 0 && h > 0 && w <= pw && h <= ph);
    assert!(s_stride >= w * 4 && d_stride >= pw * 4);
    assert!(src.len() >= h * s_stride && dst.len() >= ph * d_stride);

    let active_row_bytes = w * 4;

    for y in 0..h {
        let s_off = y * s_stride;
        let d_off = y * d_stride;
        dst[d_off..d_off + active_row_bytes].copy_from_slice(&src[s_off..s_off + active_row_bytes]);

        if pw > w {
            let last_px: [u8; 4] = dst[d_off + active_row_bytes - 4..d_off + active_row_bytes]
                .try_into()
                .unwrap();
            for x in w..pw {
                let p = d_off + x * 4;
                dst[p..p + 4].copy_from_slice(&last_px);
            }
        }
    }

    if ph > h {
        let last_valid_row_off = (h - 1) * d_stride;
        let padded_row_bytes = pw * 4;
        for y in h..ph {
            let d_off = y * d_stride;
            dst.copy_within(
                last_valid_row_off..last_valid_row_off + padded_row_bytes,
                d_off,
            );
        }
    }
}

/// Сравнивает два выровненных BGRA8-кадра по сетке 32x16 с ранним выходом на первой изменённой строке.
pub fn diff_bgra_frames(
    prev: &[u8],
    curr: &[u8],
    stride: Stride,
    grid: TileGrid,
    mask: &mut TileDirtyMask,
) {
    mask.clear();

    let s = stride.as_usize();
    let min_bytes = grid.padded_height.as_usize() * s;
    assert!(s >= grid.padded_width.as_usize() * 4);
    assert!(prev.len() >= min_bytes && curr.len() >= min_bytes);

    let tiles_x = grid.tiles_x.as_usize();
    let tiles_y = grid.tiles_y.as_usize();
    let mut tile_idx: u16 = 0;

    for ty in 0..tiles_y {
        let tile_row_base = (ty * TILE_H) * s;
        for tx in 0..tiles_x {
            let col_off = tx * TILE_ROW_BGRA_BYTES;
            let mut dirty = false;

            for r in 0..TILE_H {
                let off = tile_row_base + r * s + col_off;
                let a: &[u8; TILE_ROW_BGRA_BYTES] =
                    prev[off..off + TILE_ROW_BGRA_BYTES].try_into().unwrap();
                let b: &[u8; TILE_ROW_BGRA_BYTES] =
                    curr[off..off + TILE_ROW_BGRA_BYTES].try_into().unwrap();
                if a != b {
                    dirty = true;
                    break;
                }
            }

            if dirty {
                mask.set(TileIndex(tile_idx));
            }
            tile_idx += 1;
        }
    }
}
