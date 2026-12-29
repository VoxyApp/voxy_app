use crate::consts::{TILE_H, TILE_W};
use crate::control::VideoEncoderConfig;
use crate::scroll::MoveList;
use crate::strip::StripScale;
use crate::tile::diff::{diff_bgra_frames, diff_bgra_moved};
use crate::tile::{RirCursor, TileDirtyMask};
use crate::types::{TileCount, TileIndex};
use lib_utils::time::{Duration, Instant};

use super::encoder::TileEncoderSession;
use super::strips::tile_strip_rows;
use super::{EncodeOptions, HALF_ALL_BUDGETS, HALF_PHOTOS_BUDGETS, REPEAT_COUNT, REPEAT_DELAY_MS};

pub(super) struct SendPlan {
    pub diff_mask: TileDirtyMask,
    pub send_mask: TileDirtyMask,
    /// Отправляется после `send_mask`, на остаток бюджета.
    pub repeat_mask: TileDirtyMask,
    /// То, что ждало отправки до этого кадра: полосами это слать нельзя.
    pub older_pending: TileDirtyMask,
    pub moves: MoveList,
    pub diff_dirty: u16,
    pub rir_step: u16,
    pub diff_time: Duration,
}

impl TileEncoderSession {
    pub(super) fn strip_rows(&self, plan: &SendPlan, idx: TileIndex) -> Option<(usize, usize)> {
        tile_strip_rows(
            self.grid,
            usize::from(self.height),
            self.dst_stride.as_usize(),
            &self.prev_padded,
            &self.curr_padded,
            plan.moves.as_slice(),
            idx,
        )
    }

    /// Насколько кадр тяжелее бюджета. Оценка по изменившимся строкам, около 1 байта на пиксель.
    pub(super) fn choose_scale(&self, plan: &SendPlan, limit: usize) -> StripScale {
        let mut estimate = 0usize;
        for idx in plan.send_mask.iter_dirty() {
            let rows = (!plan.older_pending.is_set(idx) && plan.diff_mask.is_set(idx))
                .then(|| self.strip_rows(plan, idx))
                .flatten();
            let height = rows.map_or(TILE_H, |(r0, r1)| r1 - r0);
            estimate += height * TILE_W;
        }
        if estimate > limit.saturating_mul(HALF_ALL_BUDGETS) {
            StripScale::Half
        } else if estimate > limit.saturating_mul(HALF_PHOTOS_BUDGETS) {
            StripScale::HalfPhotos
        } else {
            StripScale::Full
        }
    }

    /// Вычисляет diff/scroll, обновляет очередь `pending` и при необходимости добавляет RIR.
    pub(super) fn prepare_send_plan(
        &mut self,
        cfg: &VideoEncoderConfig,
        opts: EncodeOptions,
        is_keyframe: bool,
    ) -> SendPlan {
        if is_keyframe {
            self.pending.clear();
            for i in 0..self.grid.total_tiles.as_u16() {
                self.pending.set(TileIndex(i));
            }
            self.rir = RirCursor::new();
            self.repeats.fill(1);
            self.repeat_due_ms.fill(0);

            let diff_mask = self.pending.clone();
            let send_mask = self.pending.clone();
            return SendPlan {
                diff_mask,
                send_mask,
                repeat_mask: TileDirtyMask::new(),
                older_pending: TileDirtyMask::new(),
                moves: MoveList::default(),
                diff_dirty: self.grid.total_tiles.as_u16(),
                rir_step: 0,
                diff_time: Duration::ZERO,
            };
        }

        let t_diff = Instant::now();
        let stride = self.dst_stride.as_usize();
        let (width, height) = (usize::from(self.width), usize::from(self.height));
        let total = usize::from(self.grid.total_tiles.as_u16());
        let mut moves = MoveList::default();

        // Во время скролла первый diff не нужен: сразу проверяем прошлый dy.
        let hinted = opts.enable_copy_rect && self.scroll.has_hint();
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
            if opts.enable_copy_rect && !hinted && dirty * 5 > total {
                moves =
                    self.scroll
                        .detect(&self.prev_padded, &self.curr_padded, stride, width, height);
            }
        }
        if !moves.as_slice().is_empty() {
            // Неотправленные тайлы и таймеры повторов переезжают вместе со скроллом.
            let tiles_x = self.grid.tiles_x.as_usize();
            self.pending.mutate_bits(|bits| {
                for &m in moves.as_slice() {
                    crate::scroll::propagate_pending(m, tiles_x, bits);
                }
            });
            for &m in moves.as_slice() {
                crate::scroll::propagate_repeats(
                    m,
                    tiles_x,
                    &mut self.repeats,
                    &mut self.repeat_due_ms,
                );
            }
            // prev не сдвигаем: проверенные детектором строки просто пропускаются.
            diff_bgra_moved(
                &self.prev_padded,
                &self.curr_padded,
                self.dst_stride,
                self.grid,
                moves.as_slice(),
                &mut self.mask,
            );
        }
        let diff_dirty = self.mask.dirty_count().as_u16();
        let diff_time = t_diff.elapsed();

        let diff_mask = self.mask.clone();
        let older_pending = self.pending.clone();
        self.pending.union_with(&diff_mask);

        // Только реально изменившиеся тайлы (открывшиеся строки) ставим в очередь доводки.
        let due = self.clock_ms.saturating_add(REPEAT_DELAY_MS);
        for idx in diff_mask.iter_dirty() {
            if let Some(left) = self.repeats.get_mut(idx.as_usize()) {
                *left = REPEAT_COUNT;
                self.repeat_due_ms[idx.as_usize()] = due;
            }
        }

        let send_mask = self.pending.clone();
        let mut repeat_mask = TileDirtyMask::new();
        // Полный проход после потерь у приёмника: считаем неточным всё.
        if !self.rir.is_idle() {
            for i in 0..self.grid.total_tiles.as_u16() {
                self.inexact.set(TileIndex(i));
            }
        }
        if opts.enable_rir {
            let static_stop = diff_mask.is_empty() && moves.as_slice().is_empty();
            for (i, (&left, &due)) in self.repeats.iter().zip(&self.repeat_due_ms).enumerate() {
                let idx = TileIndex(i as u16);
                let ready = self.clock_ms >= due || (static_stop && self.motion_y_bits < 8);
                if left > 0 && ready && !send_mask.is_set(idx) {
                    repeat_mask.set(idx);
                }
            }
            if !self.rir.is_idle() {
                let budget = TileCount(self.grid.total_tiles.as_u16().div_ceil(cfg.rir_divisor));
                self.rir
                    .mark_batch(self.grid, budget, true, &mut repeat_mask);
            }
        }
        let rir_step = repeat_mask.dirty_count().as_u16();

        SendPlan {
            diff_mask,
            send_mask,
            repeat_mask,
            older_pending,
            moves,
            diff_dirty,
            rir_step,
            diff_time,
        }
    }
}
