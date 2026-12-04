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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn rect() -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0))
    }

    #[test]
    fn center_when_far_from_every_edge() {
        assert_eq!(edge_for_pointer(rect(), pos2(500.0, 400.0)), Edge::Center);
    }

    #[test]
    fn edges_use_a_fraction_of_the_panel_not_fixed_pixels() {
        assert_eq!(edge_for_pointer(rect(), pos2(500.0, 790.0)), Edge::Bottom);
        assert_eq!(
            edge_for_pointer(rect(), pos2(500.0, 600.0)),
            Edge::Bottom,
            "240px от низа — уже край"
        );
        assert_eq!(edge_for_pointer(rect(), pos2(500.0, 500.0)), Edge::Center);
        assert_eq!(edge_for_pointer(rect(), pos2(10.0, 400.0)), Edge::Left);
        assert_eq!(edge_for_pointer(rect(), pos2(990.0, 400.0)), Edge::Right);
        assert_eq!(edge_for_pointer(rect(), pos2(500.0, 5.0)), Edge::Top);
    }

    #[test]
    fn corner_picks_the_nearest_edge_by_normalized_distance() {
        assert_eq!(edge_for_pointer(rect(), pos2(10.0, 790.0)), Edge::Left);
        assert_eq!(edge_for_pointer(rect(), pos2(100.0, 795.0)), Edge::Bottom);
    }

    #[test]
    fn tiny_panels_still_have_a_center() {
        let small = Rect::from_min_size(pos2(0.0, 0.0), vec2(120.0, 120.0));
        assert_eq!(edge_for_pointer(small, pos2(60.0, 60.0)), Edge::Center);
        assert_eq!(edge_for_pointer(small, pos2(5.0, 60.0)), Edge::Left);
    }

    #[test]
    fn ghost_rects_are_halves_or_everything() {
        let r = rect();
        assert_eq!(ghost_rect(r, Edge::Left).width(), 500.0);
        assert_eq!(ghost_rect(r, Edge::Right).min.x, 500.0);
        assert_eq!(ghost_rect(r, Edge::Top).height(), 400.0);
        assert_eq!(ghost_rect(r, Edge::Bottom).min.y, 400.0);
        assert_eq!(ghost_rect(r, Edge::Center), r);
    }

    #[test]
    fn split_sizes_sum_to_total_and_last_takes_the_remainder() {
        let sizes = split_sizes(3, &[0.25, 0.25], 800.0);
        assert_eq!(sizes, vec![200.0, 200.0, 400.0]);
        assert_eq!(split_sizes(1, &[], 500.0), vec![500.0]);
    }

    #[test]
    fn divider_moves_boundary_between_neighbours() {
        let mut r = vec![0.3, 0.3];
        drag_divider(&mut r, 0, 0.1);
        assert!(
            (r[0] - 0.4).abs() < 1e-6 && (r[1] - 0.2).abs() < 1e-6,
            "{r:?}"
        );
        drag_divider(&mut r, 1, 0.5);
        assert!(r[1] <= 1.0 - r[0] - MIN_RATIO + 1e-6, "{r:?}");
    }

    #[test]
    fn divider_never_shrinks_a_neighbour_below_the_minimum() {
        let mut r = vec![0.5];
        drag_divider(&mut r, 0, -10.0);
        assert!((r[0] - MIN_RATIO).abs() < 1e-6);
        drag_divider(&mut r, 0, 10.0);
        assert!((r[0] - (1.0 - MIN_RATIO)).abs() < 1e-6);
        drag_divider(&mut r, 5, 1.0);
    }
}
