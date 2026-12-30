//! Общее состояние экрана: буферы кадра, маскирование `Hidden`, `ScrollDetector`,
//! `diff`, классификация `heavy`, `Focus` и `StreamDetector`.

use crate::consts::{TILE_H, TILE_W};
use crate::scroll::{MoveList, MoveRect, ScrollDetector};
use crate::tile::diff::{copy_bgra_padded, diff_bgra_frames, diff_bgra_moved};
use crate::tile::{TileDirtyMask, TileGrid};
use crate::types::{FrameRef, Pixels, Stride, TileIndex};
use lib_utils::time::{Duration, Instant};

use super::priority::{self, Focus};
use super::stream::StreamDetector;

/// Результат анализа одного кадра (общий для базового слоя и оркестратора).
pub(super) struct ScreenAnalysis {
    pub diff_mask: TileDirtyMask,
    pub moves: MoveList,
    pub diff_dirty: u16,
    pub diff_time: Duration,
}

pub(super) struct ScreenState {
    pub width: u16,
    pub height: u16,
    pub grid: TileGrid,
    pub dst_stride: Stride,
    pub prev_padded: Vec<u8>,
    pub curr_padded: Vec<u8>,
    pub has_prev: bool,
    pub mask: TileDirtyMask,
    pub scroll: ScrollDetector,
    pub focus: Focus,
    pub heavy: TileDirtyMask,
    pub stream: StreamDetector,
    pub hidden_mask: TileDirtyMask,
}

impl ScreenState {
    pub fn new(width: u16, height: u16) -> Option<Self> {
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
            has_prev: false,
            mask: TileDirtyMask::new(),
            scroll: ScrollDetector::default(),
            focus: Focus::default(),
            heavy: TileDirtyMask::new(),
            stream: StreamDetector::new(total),
            hidden_mask: TileDirtyMask::new(),
        })
    }

    pub fn reset(&mut self) {
        self.has_prev = false;
        self.scroll.clear_hints();
        self.stream.reset();
        self.heavy.clear();
        self.mask.clear();
    }

    /// Обновляет маску скрытых тайлов и немедленно затирает их в `prev_padded`,
    /// чтобы конфиденциальные пиксели не оставались в истории и предсказаниях.
    pub fn set_hidden_mask(&mut self, mask: &TileDirtyMask) {
        self.hidden_mask = mask.clone();
        Self::mask_buffer(
            &mut self.prev_padded,
            self.dst_stride,
            self.grid,
            &self.hidden_mask,
        );
    }

    /// Копирует входной BGRA-кадр в `curr_padded` и применяет `hidden_mask` до любого анализа.
    pub fn ingest_frame(&mut self, frame: FrameRef<'_>) {
        copy_bgra_padded(
            frame.data,
            Pixels(self.width),
            Pixels(self.height),
            frame.stride,
            &mut self.curr_padded,
            self.dst_stride,
            self.grid,
        );
        if !self.hidden_mask.is_empty() {
            Self::mask_buffer(
                &mut self.curr_padded,
                self.dst_stride,
                self.grid,
                &self.hidden_mask,
            );
        }
    }

    /// Вычисляет `ScrollDetector` + `diff` для дельта-кадра (или полную маску для keyframe / первого кадра).
    pub fn analyze_motion(&mut self, is_keyframe: bool, enable_copy_rect: bool) -> ScreenAnalysis {
        if is_keyframe || !self.has_prev {
            self.mask.clear();
            for i in 0..self.grid.total_tiles.as_u16() {
                let idx = TileIndex(i);
                if !self.hidden_mask.is_set(idx) {
                    self.mask.set(idx);
                }
            }
            return ScreenAnalysis {
                diff_dirty: self.mask.dirty_count().as_u16(),
                diff_mask: self.mask.clone(),
                moves: MoveList::default(),
                diff_time: Duration::ZERO,
            };
        }

        let t_diff = Instant::now();
        let stride = self.dst_stride.as_usize();
        let (width, height) = (usize::from(self.width), usize::from(self.height));
        let total = usize::from(self.grid.total_tiles.as_u16());
        let mut moves = MoveList::default();

        let hinted = enable_copy_rect && self.scroll.has_hint();
        if hinted {
            moves = self
                .scroll
                .detect(&self.prev_padded, &self.curr_padded, stride, width, height);
        }
        if moves.as_slice().is_empty() {
            diff_bgra_frames(
                &self.prev_padded,
                &self.curr_padded,
                self.dst_stride,
                self.grid,
                &mut self.mask,
            );
            let dirty = usize::from(self.mask.dirty_count().as_u16());
            if enable_copy_rect && !hinted && dirty * 5 > total {
                moves =
                    self.scroll
                        .detect(&self.prev_padded, &self.curr_padded, stride, width, height);
            }
        }
        if !moves.as_slice().is_empty() {
            diff_bgra_moved(
                &self.prev_padded,
                &self.curr_padded,
                self.dst_stride,
                self.grid,
                moves.as_slice(),
                &mut self.mask,
            );
        }

        // Гарантируем, что скрытые тайлы не попадают в `diff_mask`.
        if !self.hidden_mask.is_empty() {
            self.mask.mutate_bits(|bits| {
                for (w, &h) in bits.iter_mut().zip(&self.hidden_mask.bits) {
                    *w &= !h;
                }
            });
        }

        let diff_dirty = self.mask.dirty_count().as_u16();
        ScreenAnalysis {
            diff_mask: self.mask.clone(),
            moves,
            diff_dirty,
            diff_time: t_diff.elapsed(),
        }
    }

    /// Обновляет `heavy` и `StreamDetector` по результатам анализа кадра.
    pub fn update_classifiers(
        &mut self,
        now_ms: u32,
        is_keyframe: bool,
        diff_mask: &TileDirtyMask,
        moves: &[MoveRect],
    ) {
        let tiles_x = self.grid.tiles_x.as_usize();
        let stride = self.dst_stride.as_usize();

        let mut changed = diff_mask.clone();
        changed.mutate_bits(|bits| {
            for &m in moves {
                crate::scroll::mark_tiles(m, tiles_x, bits);
            }
            for (w, &h) in bits.iter_mut().zip(&self.hidden_mask.bits) {
                *w &= !h;
            }
        });
        for idx in changed.iter_dirty() {
            let i = idx.as_usize();
            if priority::is_heavy(&self.curr_padded, stride, i % tiles_x, i / tiles_x) {
                self.heavy.set(idx);
            } else {
                self.heavy.clear_bit(idx);
            }
        }

        if is_keyframe {
            self.stream.reset();
        } else {
            self.stream
                .observe(now_ms, diff_mask, &self.heavy, moves, tiles_x);
        }
    }

    /// Завершает тик: меняет `prev_padded` и `curr_padded` местами.
    #[inline]
    pub fn commit_frame(&mut self) {
        std::mem::swap(&mut self.prev_padded, &mut self.curr_padded);
        self.has_prev = true;
    }

    /// Затирает тайлы из `mask` нулями прямо в буфере.
    /// Альфа-канал не используется кодеком (YCoCg читает только BGR).
    fn mask_buffer(buf: &mut [u8], stride: Stride, grid: TileGrid, mask: &TileDirtyMask) {
        if mask.is_empty() {
            return;
        }
        let tiles_x = grid.tiles_x.as_usize();
        let stride = stride.as_usize();
        for idx in mask.iter_dirty() {
            let i = idx.as_usize();
            let tx = i % tiles_x;
            let ty = i / tiles_x;
            let x_bytes = tx * TILE_W * 4;
            for row in 0..TILE_H {
                let start = (ty * TILE_H + row) * stride + x_bytes;
                if let Some(slice) = buf.get_mut(start..start + TILE_W * 4) {
                    slice.fill(0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_frame_returns_full_non_hidden_mask() {
        let mut screen = ScreenState::new(64, 32).expect("screen"); // 2x2 тайла
        let mut hidden = TileDirtyMask::new();
        hidden.set(TileIndex(1));
        screen.set_hidden_mask(&hidden);

        let frame = vec![200u8; 64 * 32 * 4];
        screen.ingest_frame(FrameRef::dense(&frame, 64));
        let analysis = screen.analyze_motion(false, true);

        assert_eq!(analysis.diff_dirty, 3);
        assert!(analysis.diff_mask.is_set(TileIndex(0)));
        assert!(!analysis.diff_mask.is_set(TileIndex(1)));
        assert!(analysis.diff_mask.is_set(TileIndex(2)));
        assert!(analysis.diff_mask.is_set(TileIndex(3)));
    }

    #[test]
    fn hidden_tiles_are_zeroed_in_both_buffers_and_excluded_from_diff() {
        let mut screen = ScreenState::new(64, 32).expect("screen"); // 2x2 тайла
        let mut frame = vec![120u8; 64 * 32 * 4];

        // Кадр 1 без маски: prev_padded заполнен ненулевыми пикселями.
        screen.ingest_frame(FrameRef::dense(&frame, 64));
        screen.commit_frame();

        // Включаем Hidden на тайле 0 — prev_padded должен затереться сразу.
        let mut hidden = TileDirtyMask::new();
        hidden.set(TileIndex(0));
        screen.set_hidden_mask(&hidden);
        assert!(screen.prev_padded[..TILE_W * 4].iter().all(|&b| b == 0));

        // Меняем содержимое в скрытом тайле 0 и в видимом тайле 3.
        for y in 0..TILE_H {
            for x in 0..TILE_W {
                let p = (y * 64 + x) * 4;
                frame[p..p + 4].copy_from_slice(&[250, 10, 20, 255]);
            }
        }
        for y in TILE_H..32 {
            for x in TILE_W..64 {
                let p = (y * 64 + x) * 4;
                frame[p..p + 4].copy_from_slice(&[10, 250, 20, 255]);
            }
        }

        screen.ingest_frame(FrameRef::dense(&frame, 64));
        assert!(screen.curr_padded[..TILE_W * 4].iter().all(|&b| b == 0));

        let analysis = screen.analyze_motion(false, false);
        assert!(!analysis.diff_mask.is_set(TileIndex(0)));
        assert!(analysis.diff_mask.is_set(TileIndex(3)));
    }
}
