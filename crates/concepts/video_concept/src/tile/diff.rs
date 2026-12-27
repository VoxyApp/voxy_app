use crate::consts::{TILE_H, TILE_W};
use crate::scroll::MoveRect;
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
    let active_row_bytes = w * 4;

    assert!(w > 0 && h > 0 && w <= pw && h <= ph);
    assert!(s_stride >= active_row_bytes && d_stride >= pw * 4);
    assert!(src.len() >= (h - 1) * s_stride + active_row_bytes);
    assert!(dst.len() >= ph * d_stride);

    if pw == w && s_stride == d_stride {
        let len = (h - 1) * d_stride + active_row_bytes;
        dst[..len].copy_from_slice(&src[..len]);
    } else {
        for y in 0..h {
            let s_off = y * s_stride;
            let d_off = y * d_stride;
            dst[d_off..d_off + active_row_bytes]
                .copy_from_slice(&src[s_off..s_off + active_row_bytes]);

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
    diff_bgra_moved(prev, curr, stride, grid, &[], mask);
}

/// Строки столбца тайлов `tx`, уже проверенные детектором: (от, до, неясно).
/// «Неясно» = сдвиг задел только часть столбца: сравнивать с несдвинутым prev нельзя.
fn moved_rows(moves: &[MoveRect], tx: usize, padded_w: usize) -> (usize, usize, bool) {
    let left = tx * TILE_W;
    for m in moves {
        let (from, to) = (usize::from(m.x), usize::from(m.x) + usize::from(m.w));
        if from >= left + TILE_W || to <= left {
            continue;
        }
        // Правый край кадра: за ним только невидимое выравнивание.
        let covers = from <= left && (left + TILE_W <= to || to + TILE_W > padded_w);
        if !covers {
            return (0, 0, true);
        }
        return (usize::from(m.y), usize::from(m.y) + usize::from(m.h), false);
    }
    (0, 0, false)
}

/// Диапазон изменившихся у приёмника строк тайла (внутри тайла), если тайл целиком понятен.
pub fn changed_rows(
    prev: &[u8],
    curr: &[u8],
    stride: usize,
    padded_w: usize,
    moves: &[MoveRect],
    tx: usize,
    ty: usize,
) -> Option<(usize, usize)> {
    let (skip_from, skip_to, unsure) = moved_rows(moves, tx, padded_w);
    if unsure {
        return None;
    }
    let changed = |r: &usize| {
        let y = ty * TILE_H + r;
        let at = y * stride + tx * TILE_W * 4;
        !(skip_from..skip_to).contains(&y)
            && prev.get(at..at + TILE_W * 4) != curr.get(at..at + TILE_W * 4)
    };
    let first = (0..TILE_H).find(changed)?;
    let last = (0..TILE_H).rev().find(changed)?;
    Some((first, last + 1))
}

/// Остаток после компенсации сдвигов: строки внутри `MoveRect` не сравниваются.
///
/// `moves` должны быть получены `ScrollDetector::detect` для этой же пары кадров: он уже
/// проверил `curr[y] == prev[y - dy]` побайтно. Для непроверенных rects (например, от ОС)
/// эта функция не годится.
pub fn diff_bgra_moved(
    prev: &[u8],
    curr: &[u8],
    stride: Stride,
    grid: TileGrid,
    moves: &[MoveRect],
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

            let (skip_from, skip_to, unsure) = moved_rows(moves, tx, grid.padded_width.as_usize());
            dirty |= unsure;

            for r in 0..TILE_H {
                if (skip_from..skip_to).contains(&(ty * TILE_H + r)) {
                    continue;
                }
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
