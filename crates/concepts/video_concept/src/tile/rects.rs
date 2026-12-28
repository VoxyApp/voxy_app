use crate::consts::{MAX_DIRTY_RECTS, TILE_H_SHIFT, TILE_W_SHIFT};
use crate::tile::{TileDirtyMask, TileGrid};
use crate::types::Pixels;

/// Прямоугольник обновления текстуры в пиксельных координатах (выровнен по 32x16).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: Pixels,
    pub y: Pixels,
    pub width: Pixels,
    pub height: Pixels,
}

/// Стековый список прямоугольников обновления (0 аллокаций, максимум `MAX_DIRTY_RECTS`).
#[derive(Debug, Clone, Copy)]
pub struct DirtyRectList {
    rects: [DirtyRect; MAX_DIRTY_RECTS],
    len: usize,
}

impl Default for DirtyRectList {
    fn default() -> Self {
        Self::new()
    }
}

impl DirtyRectList {
    pub const fn new() -> Self {
        Self {
            rects: [DirtyRect {
                x: Pixels(0),
                y: Pixels(0),
                width: Pixels(0),
                height: Pixels(0),
            }; MAX_DIRTY_RECTS],
            len: 0,
        }
    }

    #[inline(always)]
    pub fn as_slice(&self) -> &[DirtyRect] {
        &self.rects[..self.len]
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct TileBox {
    x0: u16,
    y0: u16,
    x1: u16,
    y1: u16,
}

impl TileBox {
    #[inline(always)]
    const fn area(self) -> u32 {
        (self.x1 - self.x0) as u32 * (self.y1 - self.y0) as u32
    }

    #[inline(always)]
    const fn union(self, other: Self) -> Self {
        Self {
            x0: if self.x0 < other.x0 {
                self.x0
            } else {
                other.x0
            },
            y0: if self.y0 < other.y0 {
                self.y0
            } else {
                other.y0
            },
            x1: if self.x1 > other.x1 {
                self.x1
            } else {
                other.x1
            },
            y1: if self.y1 > other.y1 {
                self.y1
            } else {
                other.y1
            },
        }
    }

    #[inline(always)]
    const fn merge_waste(self, other: Self) -> (u32, u32) {
        let u = self.union(other).area();
        let waste = u.saturating_sub(self.area() + other.area());
        (waste, u)
    }

    #[inline(always)]
    const fn to_pixel_rect(self) -> DirtyRect {
        DirtyRect {
            x: Pixels(self.x0 << TILE_W_SHIFT),
            y: Pixels(self.y0 << TILE_H_SHIFT),
            width: Pixels((self.x1 - self.x0) << TILE_W_SHIFT),
            height: Pixels((self.y1 - self.y0) << TILE_H_SHIFT),
        }
    }
}

fn push_or_merge(boxes: &mut [TileBox; MAX_DIRTY_RECTS], count: &mut usize, new_box: TileBox) {
    // 1. Бесплатное вертикальное продление при точном совпадении границ по X.
    for b in boxes.iter_mut().take(*count) {
        if b.x0 == new_box.x0 && b.x1 == new_box.x1 && b.y1 == new_box.y0 {
            b.y1 = new_box.y1;
            return;
        }
    }

    // 2. Есть свободный слот — добавляем без слияния.
    if *count < MAX_DIRTY_RECTS {
        boxes[*count] = new_box;
        *count += 1;
        return;
    }

    // 3. Все слоты заняты — выбираем слияние с минимальной лишней площадью (waste).
    let mut best_score = (u32::MAX, u32::MAX);
    let mut best_action: Option<(usize, Option<usize>)> = None;

    // Вариант A: влить new_box в один из существующих boxes[i].
    for (i, &b) in boxes.iter().enumerate() {
        let score = b.merge_waste(new_box);
        if score < best_score {
            best_score = score;
            best_action = Some((i, None));
        }
    }

    // Вариант B: слить существующую пару (i, j), а new_box положить в слот j.
    for i in 0..MAX_DIRTY_RECTS {
        for j in (i + 1)..MAX_DIRTY_RECTS {
            let score = boxes[i].merge_waste(boxes[j]);
            if score < best_score {
                best_score = score;
                best_action = Some((i, Some(j)));
            }
        }
    }

    match best_action {
        Some((i, None)) => {
            boxes[i] = boxes[i].union(new_box);
        }
        Some((i, Some(j))) => {
            boxes[i] = boxes[i].union(boxes[j]);
            boxes[j] = new_box;
        }
        None => unreachable!(),
    }
}

/// Склеивает все грязные тайлы из `mask` в не более чем `MAX_DIRTY_RECTS` пиксельных прямоугольников.
/// Гарантирует 100% покрытие каждого установленного тайла при 0 аллокациях.
pub fn coalesce_dirty_rects(grid: TileGrid, mask: &TileDirtyMask) -> DirtyRectList {
    let mut result = DirtyRectList::new();
    let tiles_x = grid.tiles_x.as_u16();
    if tiles_x == 0 || mask.is_empty() {
        return result;
    }

    let mut boxes = [TileBox::default(); MAX_DIRTY_RECTS];
    let mut count = 0usize;

    let mut iter = mask.iter_dirty();
    let Some(first) = iter.next() else {
        return result;
    };

    let mut cur_y = first.0 / tiles_x;
    let mut cur_x0 = first.0 % tiles_x;
    let mut cur_x1 = cur_x0 + 1;

    for idx in iter {
        if idx.0 >= grid.total_tiles.as_u16() {
            break;
        }
        let ty = idx.0 / tiles_x;
        let tx = idx.0 % tiles_x;
        if ty == cur_y && tx == cur_x1 {
            cur_x1 += 1;
        } else {
            push_or_merge(
                &mut boxes,
                &mut count,
                TileBox {
                    x0: cur_x0,
                    y0: cur_y,
                    x1: cur_x1,
                    y1: cur_y + 1,
                },
            );
            cur_y = ty;
            cur_x0 = tx;
            cur_x1 = tx + 1;
        }
    }

    push_or_merge(
        &mut boxes,
        &mut count,
        TileBox {
            x0: cur_x0,
            y0: cur_y,
            x1: cur_x1,
            y1: cur_y + 1,
        },
    );

    result.len = count;
    for (rect, bounds) in result.rects.iter_mut().zip(&boxes).take(count) {
        *rect = bounds.to_pixel_rect();
    }
    result
}
