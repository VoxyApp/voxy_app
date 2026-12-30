//! Детектор динамических областей (этап 1: только наблюдение, на кодирование не влияет).
//!
//! Тайл считается `Stream`, если он картинка, часто меняется и это не объясняется сдвигом.

use crate::consts::{TILE_H, TILE_W};
use crate::scroll::{MoveRect, mark_tiles};
use crate::tile::TileDirtyMask;
use crate::types::TileIndex;

/// Наблюдения чаще этого объединяются в один слот.
const SLOT_MS: u32 = 33;
/// Изменений из последних 16 слотов для входа в `Stream`.
const ENTER_CHANGES: u32 = 10;
/// Столько без изменений, и тайл снова статика.
const EXIT_QUIET_MS: u32 = 500;

#[derive(Debug)]
pub(super) struct StreamDetector {
    enabled: bool,
    /// Бит на слот, младший самый новый. Слот это наблюдение, а не отрезок времени:
    /// при пропуске кадров один скачок после паузы не заполняет всё окно.
    history: Box<[u16]>,
    last_change_ms: Box<[u32]>,
    slot_changed: TileDirtyMask,
    slot_start_ms: u32,
    stream: TileDirtyMask,
}

impl StreamDetector {
    pub fn new(total_tiles: usize) -> Self {
        Self {
            enabled: false,
            history: vec![0; total_tiles].into_boxed_slice(),
            last_change_ms: vec![0; total_tiles].into_boxed_slice(),
            slot_changed: TileDirtyMask::new(),
            slot_start_ms: 0,
            stream: TileDirtyMask::new(),
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.reset();
        }
        self.enabled = enabled;
    }

    pub fn tiles(&self) -> &TileDirtyMask {
        &self.stream
    }

    pub fn reset(&mut self) {
        self.history.fill(0);
        self.slot_changed.clear();
        self.stream.clear();
    }

    /// `changed` это остаток diff после компенсации сдвигов.
    pub fn observe(
        &mut self,
        now_ms: u32,
        changed: &TileDirtyMask,
        heavy: &TileDirtyMask,
        moves: &[MoveRect],
        tiles_x: usize,
    ) {
        if !self.enabled {
            return;
        }
        self.apply_moves(changed, moves, tiles_x);
        if now_ms.saturating_sub(self.slot_start_ms) < SLOT_MS {
            return;
        }
        self.slot_start_ms = now_ms;

        for (i, (history, last)) in self
            .history
            .iter_mut()
            .zip(self.last_change_ms.iter_mut())
            .enumerate()
        {
            let idx = TileIndex(i as u16);
            let bit = self.slot_changed.is_set(idx);
            *history = *history << 1 | u16::from(bit);
            if bit {
                *last = now_ms;
            }
            if now_ms.saturating_sub(*last) >= EXIT_QUIET_MS {
                *history = 0;
                self.stream.clear_bit(idx);
            } else if history.count_ones() >= ENTER_CHANGES && heavy.is_set(idx) {
                self.stream.set(idx);
            }
        }
        self.slot_changed.clear();
    }

    /// Накапливает изменения слота, исключая то, что объясняется сдвигами.
    fn apply_moves(&mut self, changed: &TileDirtyMask, moves: &[MoveRect], tiles_x: usize) {
        let mut explained = TileDirtyMask::new();
        let mut moved = TileDirtyMask::new();
        for &m in moves {
            // Открывшаяся полоса меняется каждый кадр скролла, но это не видео.
            let height = m.dy.unsigned_abs();
            let exposed = MoveRect {
                y: if m.dy < 0 {
                    m.y.saturating_add(m.h)
                } else {
                    m.y.saturating_sub(height)
                },
                h: height,
                ..m
            };
            explained.mutate_bits(|bits| mark_tiles(exposed, tiles_x, bits));
            moved.mutate_bits(|bits| mark_tiles(m, tiles_x, bits));
        }
        // Сдвинутое содержимое приехало из другого места: прежняя история не о нём.
        for idx in moved.iter_dirty() {
            if !changed.is_set(idx)
                && let Some(history) = self.history.get_mut(idx.as_usize())
            {
                *history = 0;
                self.stream.clear_bit(idx);
            }
        }
        for idx in changed.iter_dirty() {
            let row = idx.as_usize() / tiles_x.max(1) * TILE_H;
            let column = idx.as_usize() % tiles_x.max(1) * TILE_W;
            let scrolled = explained.is_set(idx)
                || moves.iter().any(|m| {
                    // Выравнивание под нижним краем сдвига тоже меняется без смысла.
                    m.dy < 0
                        && column >= usize::from(m.x)
                        && column < usize::from(m.x) + usize::from(m.w)
                        && row >= usize::from(m.y) + usize::from(m.h)
                });
            if !scrolled {
                self.slot_changed.set(idx);
            }
        }
    }
}
