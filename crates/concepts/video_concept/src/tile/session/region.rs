//! Контракты агентной схемы регионов: идентификаторы, раскладка, `OwnerMap` и пакеты.

use lib_protocol::bytes::BytesMut;

use crate::tile::{TileDirtyMask, TileEncodeError, TileGrid};
use crate::types::{FrameId, FrameRef, Millis, Ratio, TileIndex, TileX, TileY};

/// Идентификатор региона в `OwnerMap` и сетевых пакетах.
///
/// - `0` (`BASE`) — базовый тайловый агент (`BaseTileAgent`).
/// - `1..=254` — динамические агенты (`DynRegionAgent`).
/// - `255` (`HIDDEN`) — скрытая область (маскируется до `diff` и всегда исключается из отправки).
#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegionId(pub u8);

impl RegionId {
    pub const BASE: Self = Self(0);
    pub const HIDDEN: Self = Self(u8::MAX);

    #[inline(always)]
    pub const fn is_base(self) -> bool {
        self.0 == Self::BASE.0
    }

    #[inline(always)]
    pub const fn is_hidden(self) -> bool {
        self.0 == Self::HIDDEN.0
    }

    #[inline(always)]
    pub const fn is_dynamic(self) -> bool {
        !self.is_base() && !self.is_hidden()
    }
}

/// Локальное поколение динамического региона.
///
/// Инкрементируется через `wrapping_add(1)` при ресайзе/перезапуске региона.
/// Декодер отбрасывает пакеты со старым поколением через `is_newer_than`.
#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RegionGen(pub u16);

impl RegionGen {
    #[inline(always)]
    pub const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }

    /// Новее ли `self`, чем `other`, с учётом циклического переполнения `u16`.
    /// При разнице ровно в половину диапазона (`0x8000`) возвращает `false` для сохранения антисимметрии.
    #[inline(always)]
    pub const fn is_newer_than(self, other: Self) -> bool {
        let ahead = self.0.wrapping_sub(other.0);
        ahead != 0 && ahead <= u16::MAX / 2
    }
}

/// Прямоугольник в координатах сетки тайлов 32x16.
///
/// `w`/`h` в `u8` покрывают до 255 тайлов по стороне (достаточно для 2K/4K при тайлах 32x16).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileRect {
    pub x: TileX,
    pub y: TileY,
    pub w: u8,
    pub h: u8,
}

impl TileRect {
    pub const fn new(x: TileX, y: TileY, w: u8, h: u8) -> Self {
        Self { x, y, w, h }
    }

    #[inline(always)]
    pub const fn is_empty(self) -> bool {
        self.w == 0 || self.h == 0
    }

    #[inline(always)]
    pub const fn area(self) -> u16 {
        self.w as u16 * self.h as u16
    }

    /// Обрезает прямоугольник по границам `grid`.
    pub const fn clamped_to(self, grid: TileGrid) -> Self {
        let x0 = self.x.as_u8() as u16;
        let y0 = self.y.as_u8() as u16;
        let gx = grid.tiles_x.as_u16();
        let gy = grid.tiles_y.as_u16();
        if x0 >= gx || y0 >= gy {
            return Self {
                x: self.x,
                y: self.y,
                w: 0,
                h: 0,
            };
        }
        let max_w = (gx - x0) as u8;
        let max_h = (gy - y0) as u8;
        let w = if self.w < max_w { self.w } else { max_w };
        let h = if self.h < max_h { self.h } else { max_h };
        Self {
            x: self.x,
            y: self.y,
            w,
            h,
        }
    }

    /// Помечает все тайлы прямоугольника в `mask`.
    pub fn mark_in_mask(self, grid: TileGrid, mask: &mut TileDirtyMask) {
        let r = self.clamped_to(grid);
        if r.is_empty() {
            return;
        }
        let tiles_x = grid.tiles_x.as_u16();
        let x0 = r.x.as_u8() as u16;
        let y0 = r.y.as_u8() as u16;
        for ty in y0..y0 + r.h as u16 {
            let row = ty * tiles_x;
            for tx in x0..x0 + r.w as u16 {
                mask.set(TileIndex(row + tx));
            }
        }
    }
}

#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegionMode {
    /// Поведение по умолчанию (базовый слой; может переводиться детектором в динамику).
    #[default]
    Auto = 0,
    /// Всегда базовый слой (`Sub444`), запрет на деградацию в `Stream`.
    Sharp = 1,
    /// Принудительно динамический агент (`4:2:0` / позже `H264Hw`).
    Stream = 2,
    /// Скрытая область: маскируется до `diff` и детекторов, не попадает в сеть.
    Hidden = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegionConfig {
    pub id: RegionId,
    pub rect: TileRect,
    pub mode: RegionMode,
    pub priority: u8,
    pub max_fps: u16,
    pub share: Ratio,
    pub motion_y_bits: u8,
}

/// Черновик раскладки регионов, применяемый атомарно через `commit_layout`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RegionLayout {
    pub regions: Vec<RegionConfig>,
}

impl RegionLayout {
    pub fn new() -> Self {
        Self {
            regions: Vec::new(),
        }
    }

    pub fn push(&mut self, cfg: RegionConfig) {
        self.regions.push(cfg);
    }

    /// Запекает раскладку в плоскую карту владения тайлами (`O(1)` чтение в горячем пути).
    ///
    /// Приоритет разрешения пересечений (от высшего к низшему):
    /// 1. `RegionMode::Hidden`
    /// 2. Больший `priority`
    /// 3. Меньшая площадь `rect.area()`
    /// 4. Более новый (больший) `RegionId`
    pub fn bake(&self, grid: TileGrid) -> OwnerMap {
        let mut map = OwnerMap::new(grid);
        map.rebuild(self, grid);
        map
    }
}

/// Плоская карта владельцев тайлов (`1` байт на тайл, `0` аллокаций при чтении).
///
/// Значение ячейки:
/// - `RegionId::BASE` — тайл принадлежит базовому слою;
/// - `RegionId::HIDDEN` — тайл скрыт;
/// - `1..=254` — тайл назначен конкретному динамическому агенту.
#[derive(Debug, Clone)]
pub struct OwnerMap {
    owners: Box<[RegionId]>,
    /// Переиспользуемый scratch-буфер индексов для сортировки в `rebuild`.
    order: Vec<usize>,
}

impl OwnerMap {
    pub fn new(grid: TileGrid) -> Self {
        Self {
            owners: vec![RegionId::BASE; grid.total_tiles.as_usize()].into_boxed_slice(),
            order: Vec::new(),
        }
    }

    /// Перезаписывает карту по `layout`.
    /// `RegionId::HIDDEN` в `RegionConfig` игнорируется (для скрытия используется `mode: Hidden`);
    /// `RegionId::BASE` с `Hidden`/`Stream` трактуется как `BASE`.
    pub fn rebuild(&mut self, layout: &RegionLayout, grid: TileGrid) {
        self.owners.fill(RegionId::BASE);
        if layout.regions.is_empty() {
            return;
        }

        self.order.clear();
        self.order.extend(
            layout
                .regions
                .iter()
                .enumerate()
                .filter(|(_, r)| !r.id.is_hidden())
                .map(|(i, _)| i),
        );
        self.order.sort_unstable_by(|&a, &b| {
            let ra = &layout.regions[a];
            let rb = &layout.regions[b];
            let ka = (
                ra.mode == RegionMode::Hidden && !ra.id.is_base(),
                ra.priority,
                std::cmp::Reverse(ra.rect.clamped_to(grid).area()),
                ra.id,
            );
            let kb = (
                rb.mode == RegionMode::Hidden && !rb.id.is_base(),
                rb.priority,
                std::cmp::Reverse(rb.rect.clamped_to(grid).area()),
                rb.id,
            );
            ka.cmp(&kb)
        });

        let tiles_x = grid.tiles_x.as_u16();
        for &idx in &self.order {
            let reg = &layout.regions[idx];
            let r = reg.rect.clamped_to(grid);
            if r.is_empty() {
                continue;
            }
            let owner = match reg.mode {
                RegionMode::Hidden if !reg.id.is_base() => RegionId::HIDDEN,
                RegionMode::Stream if reg.id.is_dynamic() => reg.id,
                _ => RegionId::BASE,
            };
            let x0 = r.x.as_u8() as u16;
            let y0 = r.y.as_u8() as u16;
            for ty in y0..y0 + r.h as u16 {
                let row = usize::from(ty * tiles_x);
                for tx in x0..x0 + r.w as u16 {
                    self.owners[row + usize::from(tx)] = owner;
                }
            }
        }
    }

    #[inline(always)]
    pub fn owner_of(&self, idx: TileIndex) -> RegionId {
        self.owners
            .get(idx.as_usize())
            .copied()
            .unwrap_or(RegionId::BASE)
    }

    #[inline(always)]
    pub fn as_slice(&self) -> &[RegionId] {
        &self.owners
    }

    /// Заполняет маску скрытых тайлов (`owner == RegionId::HIDDEN`).
    pub fn write_hidden_mask(&self, mask: &mut TileDirtyMask) {
        mask.clear();
        for (i, &owner) in self.owners.iter().enumerate() {
            if owner.is_hidden() {
                mask.set(TileIndex(i as u16));
            }
        }
    }

    /// Заполняет `exclude_mask` для `BaseTileAgent`.
    ///
    /// Скрытые тайлы (`HIDDEN`) исключаются **всегда** (безопасность).
    /// Динамические регионы исключаются, только если `is_active(id) == true`
    /// (т.е. агент уже выдал первый локальный keyframe).
    pub fn write_exclude_mask(
        &self,
        mask: &mut TileDirtyMask,
        mut is_active: impl FnMut(RegionId) -> bool,
    ) {
        mask.clear();
        for (i, &owner) in self.owners.iter().enumerate() {
            if owner.is_hidden() || (owner.is_dynamic() && is_active(owner)) {
                mask.set(TileIndex(i as u16));
            }
        }
    }
}

/// Zero-alloc ссылка на готовый пакет региона для отправки в транспорт / `DisplayDecoder`.
///
/// `payload` валиден только на время вызова колбэка `on_packet` — транспорт копирует или
/// отправляет данные сразу. Декодер маршрутизирует пакет по `region_id` и отбрасывает
/// устаревшие `generation`.
#[derive(Debug, Clone, Copy)]
pub struct RegionPacketRef<'a> {
    pub region_id: RegionId,
    pub generation: RegionGen,
    pub frame_id: FrameId,
    pub is_keyframe: bool,
    pub payload: &'a [u8],
}

/// Входные параметры тика для динамического агента.
#[derive(Debug, Clone, Copy)]
pub struct RegionTick {
    pub now_ms: u32,
    pub dt: Millis,
    pub max_bytes: Option<u32>,
    pub force_keyframe: bool,
}

/// Короткий отчёт агента оркестратору по итогам тика.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RegionReport {
    pub bytes_written: usize,
    pub emitted_keyframe: bool,
    pub has_backlog: bool,
}

/// Контракт изолированного динамического агента (`region_id > 0`).
/// `Send` заложен под будущий параллелизм; в MVP `encode` вызывается в потоке координатора.
pub trait RegionAgent: Send {
    fn region_id(&self) -> RegionId;
    fn generation(&self) -> RegionGen;
    fn rect(&self) -> TileRect;
    fn encode(
        &mut self,
        frame: FrameRef<'_>,
        tick: RegionTick,
        out: &mut BytesMut,
    ) -> Result<RegionReport, TileEncodeError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Pixels;

    fn grid_10x10() -> TileGrid {
        // 320x160 -> 10x10 тайлов 32x16
        TileGrid::from_dimensions(Pixels(320), Pixels(160)).expect("grid")
    }

    fn rect(x: u8, y: u8, w: u8, h: u8) -> TileRect {
        TileRect::new(TileX::new_masked(x), TileY::new_masked(y), w, h)
    }

    fn cfg(id: u8, r: TileRect, mode: RegionMode, priority: u8) -> RegionConfig {
        RegionConfig {
            id: RegionId(id),
            rect: r,
            mode,
            priority,
            max_fps: 30,
            share: Ratio::from_percent(25),
            motion_y_bits: 5,
        }
    }

    #[test]
    fn region_id_and_gen_semantics() {
        assert!(RegionId::BASE.is_base());
        assert!(RegionId::HIDDEN.is_hidden());
        assert!(RegionId(1).is_dynamic());
        assert!(RegionId(254).is_dynamic());
        assert!(!RegionId::BASE.is_dynamic());
        assert!(!RegionId::HIDDEN.is_dynamic());

        let g0 = RegionGen(u16::MAX);
        let g1 = g0.next();
        assert_eq!(g1, RegionGen(0));
        assert!(g1.is_newer_than(g0));
        assert!(!g0.is_newer_than(g1));
        assert!(!g0.is_newer_than(g0));
    }

    #[test]
    fn hidden_always_wins_over_dynamic_regardless_of_priority_and_area() {
        let grid = grid_10x10();
        let mut layout = RegionLayout::new();
        layout.push(cfg(1, rect(0, 0, 10, 10), RegionMode::Hidden, 0));
        layout.push(cfg(10, rect(2, 2, 2, 2), RegionMode::Stream, 255));

        let map = layout.bake(grid);
        for i in 0..grid.total_tiles.as_u16() {
            assert_eq!(map.owner_of(TileIndex(i)), RegionId::HIDDEN);
        }
    }

    #[test]
    fn dynamic_precedence_priority_then_area_then_newer_id() {
        let grid = grid_10x10();
        let mut layout = RegionLayout::new();
        layout.push(cfg(1, rect(0, 0, 6, 6), RegionMode::Stream, 10));
        layout.push(cfg(2, rect(2, 2, 3, 3), RegionMode::Stream, 10));
        layout.push(cfg(3, rect(2, 2, 3, 3), RegionMode::Stream, 10));
        layout.push(cfg(4, rect(0, 0, 2, 2), RegionMode::Stream, 20));
        layout.push(cfg(5, rect(4, 4, 2, 2), RegionMode::Sharp, 30));

        let map = layout.bake(grid);
        let at = |x: u16, y: u16| map.owner_of(TileIndex(y * 10 + x));

        assert_eq!(at(0, 0), RegionId(4));
        assert_eq!(at(0, 5), RegionId(1));
        assert_eq!(at(2, 2), RegionId(3));
        assert_eq!(at(4, 4), RegionId::BASE);
        assert_eq!(at(9, 9), RegionId::BASE);
    }

    #[test]
    fn exclude_mask_always_includes_hidden_and_gates_inactive_dynamic() {
        let grid = grid_10x10();
        let mut layout = RegionLayout::new();
        layout.push(cfg(1, rect(0, 0, 2, 2), RegionMode::Hidden, 0));
        layout.push(cfg(2, rect(4, 0, 2, 2), RegionMode::Stream, 10));

        let map = layout.bake(grid);
        let mut exclude = TileDirtyMask::new();

        map.write_exclude_mask(&mut exclude, |_| false);
        assert!(exclude.is_set(TileIndex(0)));
        assert!(!exclude.is_set(TileIndex(4)));

        map.write_exclude_mask(&mut exclude, |id| id == RegionId(2));
        assert!(exclude.is_set(TileIndex(0)));
        assert!(exclude.is_set(TileIndex(4)));
        assert!(!exclude.is_set(TileIndex(9)));
    }
}
