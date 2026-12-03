//! Чистая геометрия: зоны краёв панели, размеры детей сплита, ресайз разделителя.

use egui::{Pos2, Rect};

use crate::payload::Edge;
use crate::tree::{MIN_RATIO, shares};

/// Доля стороны панели, в которой курсор считается «у края».
pub const EDGE_FRACTION: f32 = 0.3;
/// Минимальная зона края в пикселях (для маленьких панелей).
pub const MIN_EDGE_ZONE: f32 = 30.0;

/// Край панели под курсором.
pub fn edge_for_pointer(rect: Rect, pointer: Pos2) -> Edge {
    let zone_x = (rect.width() * EDGE_FRACTION).max(MIN_EDGE_ZONE);
    let zone_y = (rect.height() * EDGE_FRACTION).max(MIN_EDGE_ZONE);
    let candidates = [
        ((pointer.x - rect.min.x) / zone_x, Edge::Left),
        ((rect.max.x - pointer.x) / zone_x, Edge::Right),
        ((pointer.y - rect.min.y) / zone_y, Edge::Top),
        ((rect.max.y - pointer.y) / zone_y, Edge::Bottom),
    ];
    candidates
        .into_iter()
        .filter(|(d, _)| *d < 1.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(Edge::Center, |(_, edge)| edge)
}

/// Подсветка для `edge`: половина панели у края или вся панель для центра.
pub fn ghost_rect(rect: Rect, edge: Edge) -> Rect {
    let c = rect.center();
    match edge {
        Edge::Left => Rect::from_min_max(rect.min, Pos2::new(c.x, rect.max.y)),
        Edge::Right => Rect::from_min_max(Pos2::new(c.x, rect.min.y), rect.max),
        Edge::Top => Rect::from_min_max(rect.min, Pos2::new(rect.max.x, c.y)),
        Edge::Bottom => Rect::from_min_max(Pos2::new(rect.min.x, c.y), rect.max),
        Edge::Center => rect,
    }
}

/// Размеры `n` детей вдоль оси при полной длине `total` (последний получает остаток).
pub fn split_sizes(n: usize, ratios: &[f32], total: f32) -> Vec<f32> {
    shares(ratios, n)
        .into_iter()
        .map(|s| s * total.max(0.0))
        .collect()
}

/// Сдвинуть разделитель `i` на `delta` (в долях всей длины).
pub fn drag_divider(ratios: &mut [f32], i: usize, delta: f32) {
    if i >= ratios.len() {
        return;
    }
    let pair_sum = if i + 1 < ratios.len() {
        ratios[i] + ratios[i + 1]
    } else {
        1.0 - ratios[..i].iter().sum::<f32>()
    };
    let max = (pair_sum - MIN_RATIO).max(MIN_RATIO);
    let new_ratio = (ratios[i] + delta).clamp(MIN_RATIO, max);
    let applied = new_ratio - ratios[i];
    ratios[i] = new_ratio;
    if i + 1 < ratios.len() {
        ratios[i + 1] -= applied;
    }
}
