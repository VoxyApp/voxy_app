//! Порядок уточнения: сначала текст и UI, затем картинки; внутри класса от курсора наружу.

use crate::consts::{TILE_H, TILE_W};
use crate::types::{Ratio, TileIndex};

/// Доля пикселей, равных соседу слева, ниже которой тайл считаем картинкой.
const FLAT_PERCENT_MIN: usize = 40;
/// За это время фокус почти догоняет курсор.
const FOCUS_EASE_MS: f32 = 150.0;
/// Радиус горячей зоны вокруг курсора по умолчанию, в пикселях кадра.
pub(super) const DEFAULT_HOT_RADIUS: u16 = 384;
/// Доля квоты, зарезервированная под дальний текст, пока горячие картинки в очереди.
pub(super) const DEFAULT_BACKGROUND_TEXT_SHARE: Ratio = Ratio::from_percent(75);

/// Очерёдность уточнения, меньше значит раньше.
pub(super) const HOT_TEXT: u8 = 0;
pub(super) const HOT_PICTURE: u8 = 1;
pub(super) const COLD_TEXT: u8 = 2;
pub(super) const COLD_PICTURE: u8 = 3;

pub(super) const fn tier(hot: bool, heavy: bool) -> u8 {
    match (hot, heavy) {
        (true, false) => HOT_TEXT,
        (true, true) => HOT_PICTURE,
        (false, false) => COLD_TEXT,
        (false, true) => COLD_PICTURE,
    }
}

/// Фото и шум: соседние пиксели редко совпадают. У текста и UI много ровного фона.
/// Смотрим каждую вторую строку тайла.
pub(super) fn is_heavy(bgra: &[u8], stride: usize, tx: usize, ty: usize) -> bool {
    let (mut equal, mut total) = (0, 0);
    for row in (0..TILE_H).step_by(2) {
        let at = (ty * TILE_H + row) * stride + tx * TILE_W * 4;
        let Some(line) = bgra.get(at..at + TILE_W * 4) else {
            return false;
        };
        let (pixels, _) = line.as_chunks::<4>();
        equal += pixels.windows(2).filter(|p| p[0] == p[1]).count();
        total += TILE_W - 1;
    }
    equal * 100 < total * FLAT_PERCENT_MIN
}

/// Точка, от которой расходится уточнение. Движется к курсору плавно.
#[derive(Debug, Default)]
pub(super) struct Focus {
    target: Option<(u16, u16)>,
    pos: Option<(f32, f32)>,
}

impl Focus {
    pub const fn set_target(&mut self, target: Option<(u16, u16)>) {
        self.target = target;
    }

    pub fn advance(&mut self, dt_ms: u32) {
        // Курсор ушёл с экрана: оставляем последнее место.
        let Some((tx, ty)) = self.target else { return };
        let (tx, ty) = (f32::from(tx), f32::from(ty));
        let step = (dt_ms as f32 / FOCUS_EASE_MS).min(1.0);
        let (x, y) = self.pos.unwrap_or((tx, ty));
        self.pos = Some((x + (tx - x) * step, y + (ty - y) * step));
    }

    /// Попадает ли тайл в горячую зону. Без курсора горячей зоны нет.
    pub fn is_hot(&self, idx: TileIndex, tiles_x: usize, radius: u16) -> bool {
        let radius = u64::from(radius);
        self.pos.is_some() && self.distance(idx, tiles_x, 0, false) < radius * radius
    }

    /// Квадрат расстояния от фокуса до центра тайла. Без курсора идём сверху вниз,
    /// при скролле вверх снизу вверх: так первой уточняется открывшаяся сторона.
    pub fn distance(&self, idx: TileIndex, tiles_x: usize, total: usize, scroll_up: bool) -> u64 {
        let i = idx.as_usize();
        let Some((fx, fy)) = self.pos else {
            return if scroll_up { total - i } else { i } as u64;
        };
        let x = (i % tiles_x * TILE_W + TILE_W / 2) as f32 - fx;
        let y = (i / tiles_x * TILE_H + TILE_H / 2) as f32 - fy;
        (x * x + y * y) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_ui_is_light_and_noise_is_heavy() {
        let stride = TILE_W * 4;
        let mut buf = vec![30u8; stride * TILE_H];
        assert!(!is_heavy(&buf, stride, 0, 0));
        let mut v = 1u32;
        for b in &mut buf {
            v ^= v << 13;
            v ^= v >> 17;
            v ^= v << 5;
            *b = v as u8;
        }
        assert!(is_heavy(&buf, stride, 0, 0));
    }

    #[test]
    fn focus_eases_towards_cursor() {
        let mut focus = Focus::default();
        focus.set_target(Some((0, 0)));
        focus.advance(16);
        focus.set_target(Some((1000, 0)));
        focus.advance(15);
        let near_start = focus.distance(TileIndex(0), 40, 400, false);
        assert!(near_start < 130 * 130, "moved a tenth of the way");
    }
}
