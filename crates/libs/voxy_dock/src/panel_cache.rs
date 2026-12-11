//! Кэш геометрии панелей: «грязные» панели рисуются как обычно, чистые воспроизводят
//! сохранённые `ClippedShape` без вызова `behavior.ui(...)`.
//!
//! Модуль не знает ни про `DockWorld`, ни про компоненты: ключ узла `K` и тип зон попадания
//! `H` — параметры. Решение «воспроизвести или перерисовать» — чистая функция [`decide`], её
//! можно проверять без `egui::Context`.
//!
//! Что гарантирует решение (все пункты — причины перерисовки, см. [`Reason`]):
//!
//! - компонент не умеет сообщать ревизию (`rev == None`) — **никогда не кэшируем**;
//! - изменились `rect`, `pixels_per_point`, стиль (`style_gen`) или ревизия данных;
//! - идёт drag, любое не-pointer событие ввода, открыт попап/тултип;
//! - внутри узла фокус (мигающий курсор `TextEdit`) или он анимируется;
//! - указатель внутри узла (с запасом [`FrameFacts::hover_margin`] — hover в egui отстаёт на
//!   кадр, поэтому узел «просыпается» до входа курсора) **или был внутри на момент записи**
//!   (чтобы один раз перерисоваться и погасить hover).
//!
//! Воспроизведённый узел не регистрирует виджеты, поэтому вместе с шейпами хранятся и
//! зоны попадания `H` — вызывающий возвращает их в мир при воспроизведении.

use std::hash::Hash;
use std::mem::size_of;
use std::sync::Arc;

use egui::epaint::ClippedShape;
use egui::{Context, LayerId, Pos2, Rect, Ui};
use rustc_hash::FxHashMap;

/// Прямоугольник, округлённый до физических пикселей: стабильный ключ вместо `f32`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PixelRect([i32; 4]);

impl PixelRect {
    pub fn new(rect: Rect, ppp: f32) -> Self {
        let q = |v: f32| (v * ppp).round() as i32;
        Self([q(rect.min.x), q(rect.min.y), q(rect.max.x), q(rect.max.y)])
    }
}

/// От чего зависит содержимое узла. Если что-то из этого изменилось — кэш недействителен.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeKey {
    pub rect: PixelRect,
    pub ppp_bits: u32,
    /// Счётчик смены темы/шрифтов/`visuals`, ведёт вызывающий.
    pub style_gen: u32,
    /// Ревизия данных компонента (`ComponentBehavior::dirty_rev`).
    pub rev: u64,
}

impl NodeKey {
    pub fn new(rect: Rect, ppp: f32, style_gen: u32, rev: u64) -> Self {
        Self {
            rect: PixelRect::new(rect, ppp),
            ppp_bits: ppp.to_bits(),
            style_gen,
            rev,
        }
    }
}

/// Факты о кадре, одинаковые для всех узлов; считаются один раз в начале кадра.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameFacts {
    pub pointer: Option<Pos2>,
    /// Идёт перетаскивание (dock или egui).
    pub dragging: bool,
    /// Во входе есть что-то кроме движения указателя (клик, колесо, клавиши, текст, файлы…).
    pub non_pointer_input: bool,
    /// Открыт попап, меню или тултип.
    pub popup_open: bool,
    /// Запас вокруг `rect`, в котором указатель уже считается «внутри».
    pub hover_margin: f32,
}

impl Default for FrameFacts {
    fn default() -> Self {
        Self {
            pointer: None,
            dragging: false,
            non_pointer_input: false,
            popup_open: false,
            hover_margin: 8.0,
        }
    }
}

/// Почему узел надо рисовать заново.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Компонент не умеет сообщать ревизию.
    Uncacheable,
    NoEntry,
    RectChanged,
    PppChanged,
    StyleChanged,
    RevChanged,
    Dragging,
    Input,
    Popup,
    Focus,
    Animating,
    PointerInside,
    /// Указатель был внутри при записи кэша: один раз перерисоваться и погасить hover.
    PointerWasInside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Replay,
    Redraw(Reason),
}

/// Что известно об узле на этом кадре.
#[derive(Clone, Copy, Debug)]
pub struct NodeFacts {
    pub rect: Rect,
    /// Внутри узла сфокусированный виджет.
    pub focus_inside: bool,
    /// Узел анимируется или просил `request_repaint*`.
    pub animating: bool,
}

/// Запись кэша об узле (то, что сравнивает [`decide`]).
#[derive(Clone, Copy, Debug)]
pub struct EntryMeta {
    pub key: NodeKey,
    /// Указатель был внутри узла (с запасом) в момент записи.
    pub had_pointer: bool,
}

/// Чистое решение: воспроизвести ли сохранённое. Порядок проверок — это порядок `Reason`.
pub fn decide(
    entry: Option<&EntryMeta>,
    key: Option<&NodeKey>,
    facts: &FrameFacts,
    node: &NodeFacts,
) -> Decision {
    let Some(key) = key else {
        return Decision::Redraw(Reason::Uncacheable);
    };
    let Some(entry) = entry else {
        return Decision::Redraw(Reason::NoEntry);
    };
    if entry.key.rect != key.rect {
        return Decision::Redraw(Reason::RectChanged);
    }
    if entry.key.ppp_bits != key.ppp_bits {
        return Decision::Redraw(Reason::PppChanged);
    }
    if entry.key.style_gen != key.style_gen {
        return Decision::Redraw(Reason::StyleChanged);
    }
    if entry.key.rev != key.rev {
        return Decision::Redraw(Reason::RevChanged);
    }
    if facts.dragging {
        return Decision::Redraw(Reason::Dragging);
    }
    if facts.non_pointer_input {
        return Decision::Redraw(Reason::Input);
    }
    if facts.popup_open {
        return Decision::Redraw(Reason::Popup);
    }
    if node.focus_inside {
        return Decision::Redraw(Reason::Focus);
    }
    if node.animating {
        return Decision::Redraw(Reason::Animating);
    }
    if pointer_near(facts, node.rect) {
        return Decision::Redraw(Reason::PointerInside);
    }
    if entry.had_pointer {
        return Decision::Redraw(Reason::PointerWasInside);
    }
    Decision::Replay
}

/// Указатель внутри `rect` (с запасом)?
pub fn pointer_near(facts: &FrameFacts, rect: Rect) -> bool {
    facts
        .pointer
        .is_some_and(|p| rect.expand(facts.hover_margin).contains(p))
}

/// Сохранённые шейпы и зоны попадания узла для воспроизведения.
pub type ReplayParts<H> = (Arc<[ClippedShape]>, Arc<[H]>);

/// Счётчики для замеров и тестов.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub replays: u64,
    pub redraws: u64,
    pub stores: u64,
    pub evictions: u64,
    pub bytes: usize,
}

struct Entry<H, X> {
    meta: EntryMeta,
    shapes: Arc<[ClippedShape]>,
    hits: Arc<[H]>,
    /// Данные вызывающего, нужные для воспроизведения (например, размер и начало узла).
    extra: X,
    bytes: usize,
    last_used: u64,
}

/// Кэш геометрии узлов. `K` — ключ узла (например, `ComponentId`), `H` — зона попадания,
/// `X` — произвольные данные записи (по умолчанию нет).
pub struct PanelCache<K, H, X = ()> {
    entries: FxHashMap<K, Entry<H, X>>,
    max_bytes: usize,
    tick: u64,
    stats: CacheStats,
}

impl<K: Hash + Eq + Copy, H, X: Copy> PanelCache<K, H, X> {
    /// Бюджет по умолчанию: 8 МиБ геометрии.
    pub const DEFAULT_MAX_BYTES: usize = 8 * 1024 * 1024;

    pub fn new(max_bytes: usize) -> Self {
        Self {
            entries: FxHashMap::default(),
            max_bytes,
            tick: 0,
            stats: CacheStats::default(),
        }
    }

    pub fn stats(&self) -> CacheStats {
        self.stats
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// Решить для узла `id`. При `Replay` запись помечается свежей.
    pub fn lookup(
        &mut self,
        id: &K,
        key: Option<&NodeKey>,
        facts: &FrameFacts,
        node: &NodeFacts,
    ) -> Decision {
        self.tick += 1;
        let meta = self.entries.get(id).map(|e| e.meta);
        let decision = decide(meta.as_ref(), key, facts, node);
        match decision {
            Decision::Replay => {
                self.stats.replays += 1;
                if let Some(entry) = self.entries.get_mut(id) {
                    entry.last_used = self.tick;
                }
            }
            Decision::Redraw(_) => self.stats.redraws += 1,
        }
        decision
    }

    /// Сохраненные шейпы и зоны (дешёвое клонирование `Arc`) для воспроизведения.
    pub fn replay_parts(&self, id: &K) -> Option<ReplayParts<H>> {
        let e = self.entries.get(id)?;
        Some((Arc::clone(&e.shapes), Arc::clone(&e.hits)))
    }

    /// Данные записи, сохранённые вместе с геометрией.
    pub fn extra(&self, id: &K) -> Option<X> {
        self.entries.get(id).map(|e| e.extra)
    }

    /// Записать результат отрисовки узла.
    pub fn store(
        &mut self,
        id: K,
        key: NodeKey,
        shapes: Vec<ClippedShape>,
        hits: Vec<H>,
        pointer_near: bool,
    ) where
        X: Default,
    {
        self.store_with(id, key, shapes, hits, pointer_near, X::default());
    }

    /// То же, с данными вызывающего.
    pub fn store_with(
        &mut self,
        id: K,
        key: NodeKey,
        shapes: Vec<ClippedShape>,
        hits: Vec<H>,
        pointer_near: bool,
        extra: X,
    ) {
        self.tick += 1;
        let bytes = shapes.len() * size_of::<ClippedShape>() + hits.len() * size_of::<H>();
        let entry = Entry {
            meta: EntryMeta {
                key,
                had_pointer: pointer_near,
            },
            shapes: shapes.into(),
            hits: hits.into(),
            extra,
            bytes,
            last_used: self.tick,
        };
        if let Some(old) = self.entries.insert(id, entry) {
            self.stats.bytes -= old.bytes;
        }
        self.stats.bytes += bytes;
        self.stats.stores += 1;
        self.enforce_budget(&id);
    }

    /// Оставить только записи, для которых `keep` истинно (после выгрузки сообщений).
    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        let mut freed = 0usize;
        self.entries.retain(|k, e| {
            let keep = keep(k);
            if !keep {
                freed += e.bytes;
            }
            keep
        });
        self.stats.bytes -= freed;
    }

    /// Выгрузить самые давно использованные записи, пока не уложимся в бюджет.
    /// Только что записанный узел не выгружается.
    fn enforce_budget(&mut self, keep: &K) {
        while self.stats.bytes > self.max_bytes {
            let victim = self
                .entries
                .iter()
                .filter(|(k, _)| *k != keep)
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| *k);
            let Some(victim) = victim else { break };
            self.remove(&victim);
            self.stats.evictions += 1;
        }
    }

    /// Закрыт компонент или узел: убрать запись.
    pub fn remove(&mut self, id: &K) {
        if let Some(old) = self.entries.remove(id) {
            self.stats.bytes -= old.bytes;
        }
    }

    /// Перестройка дерева, смена темы или DPI: сбросить всё.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.stats.bytes = 0;
    }
}

impl<K: Hash + Eq + Copy, H, X: Copy> Default for PanelCache<K, H, X> {
    fn default() -> Self {
        Self::new(Self::DEFAULT_MAX_BYTES)
    }
}

// ---------------------------------------------------------------------------
// Захват и воспроизведение шейпов (публичный API egui, без форка)
// ---------------------------------------------------------------------------

/// Метка начала записи: слой и индекс следующей фигуры в нём.
#[derive(Clone, Copy, Debug)]
pub struct PaintMark {
    layer: LayerId,
    start: usize,
    /// `clip_rect` слоя на момент начала записи (нужен для воспроизведения со сдвигом).
    pub clip: Rect,
}

/// Начать запись шейпов, которые узел нарисует в слой `ui`.
pub fn begin_capture(ui: &Ui) -> PaintMark {
    let layer = ui.layer_id();
    let start = ui
        .ctx()
        .graphics(|g| g.get(layer).map_or(0, |list| list.next_idx().0));
    PaintMark {
        layer,
        start,
        clip: ui.clip_rect(),
    }
}

/// Забрать всё, что нарисовано с момента [`begin_capture`]. `out` переиспользуется.
/// Фигуры из других слоёв (попапы, тултипы) сюда не попадают.
pub fn finish_capture(ctx: &Context, mark: PaintMark, out: &mut Vec<ClippedShape>) {
    out.clear();
    ctx.graphics(|g| {
        if let Some(list) = g.get(mark.layer) {
            out.extend(list.all_entries().skip(mark.start).cloned());
        }
    });
}

/// Воспроизвести сохранённые шейпы со сдвигом `delta` (узел переехал, например, при прокрутке
/// ленты, а содержимое то же). `captured_clip` — `PaintMark::clip` записи: фигуры, нарисованные
/// под областью просмотра, остаются под *текущей* областью просмотра; собственные, более узкие
/// отсечения узла переезжают вместе с ним.
pub fn replay_translated(ui: &Ui, shapes: &[ClippedShape], delta: egui::Vec2, captured_clip: Rect) {
    if delta == egui::Vec2::ZERO && ui.clip_rect() == captured_clip {
        return replay(ui, shapes);
    }
    let layer = ui.layer_id();
    let viewport = ui.clip_rect();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for s in shapes {
            let mut shape = s.shape.clone();
            shape.translate(delta);
            let clip = if s.clip_rect == captured_clip {
                viewport
            } else {
                s.clip_rect.translate(delta).intersect(viewport)
            };
            list.add(clip, shape);
        }
    });
}

/// Узел можно записывать в кэш, только если он целиком внутри видимой области: виджеты egui не
/// рисуют то, что вне `clip_rect` (`is_rect_visible`), и запись частично видимого узла
/// потеряла бы эти фигуры при воспроизведении на другой позиции.
pub fn fully_visible(ui: &Ui, rect: Rect) -> bool {
    ui.clip_rect().contains_rect(rect)
}

/// Факты кадра, общие для всех узлов: указатель, ввод, попапы. `dragging_extra` — перетаскивание,
/// о котором знает вызывающий (например, dock).
///
/// Колесо и касания не считаются «вводом, будящим всё»: они меняют только то, что под
/// указателем, а узлы под указателем и так перерисовываются.
pub fn read_frame_facts(ctx: &Context, dragging_extra: bool) -> FrameFacts {
    // Эти вызовы берут собственные блокировки контекста — вне `ctx.input`.
    let dragging = dragging_extra || ctx.dragged_id().is_some();
    let popup_open = egui::Popup::is_any_open(ctx);
    ctx.input(|i| FrameFacts {
        pointer: i.pointer.latest_pos(),
        dragging,
        non_pointer_input: i.events.iter().any(|e| {
            !matches!(
                e,
                egui::Event::PointerMoved(_)
                    | egui::Event::PointerGone
                    | egui::Event::MouseWheel { .. }
                    | egui::Event::Touch { .. }
            )
        }) || !i.raw.dropped_files.is_empty()
            || !i.raw.hovered_files.is_empty(),
        popup_open,
        ..FrameFacts::default()
    })
}

/// Воспроизвести сохранённые шейпы в слой `ui`.
pub fn replay(ui: &Ui, shapes: &[ClippedShape]) {
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for s in shapes {
            list.add(s.clip_rect, s.shape.clone());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Event, Shape, Vec2, pos2, vec2};

    fn rect() -> Rect {
        Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 100.0))
    }

    fn key(rev: u64) -> NodeKey {
        NodeKey::new(rect(), 1.0, 0, rev)
    }

    fn meta(rev: u64, had_pointer: bool) -> EntryMeta {
        EntryMeta {
            key: key(rev),
            had_pointer,
        }
    }

    fn node() -> NodeFacts {
        NodeFacts {
            rect: rect(),
            focus_inside: false,
            animating: false,
        }
    }

    fn far() -> FrameFacts {
        FrameFacts {
            pointer: Some(pos2(900.0, 900.0)),
            ..FrameFacts::default()
        }
    }

    #[test]
    fn clean_node_with_a_far_pointer_replays() {
        let m = meta(1, false);
        assert_eq!(decide(Some(&m), Some(&key(1)), &far(), &node()), Decision::Replay);
        let none = FrameFacts::default();
        assert_eq!(decide(Some(&m), Some(&key(1)), &none, &node()), Decision::Replay);
    }

    #[test]
    fn component_without_a_revision_is_never_cached() {
        let m = meta(1, false);
        assert_eq!(
            decide(Some(&m), None, &far(), &node()),
            Decision::Redraw(Reason::Uncacheable)
        );
    }

    #[test]
    fn missing_entry_redraws() {
        assert_eq!(
            decide(None, Some(&key(1)), &far(), &node()),
            Decision::Redraw(Reason::NoEntry)
        );
    }

    #[test]
    fn key_changes_each_invalidate() {
        let m = meta(1, false);
        let moved = NodeKey::new(rect().translate(Vec2::new(5.0, 0.0)), 1.0, 0, 1);
        assert_eq!(
            decide(Some(&m), Some(&moved), &far(), &node()),
            Decision::Redraw(Reason::RectChanged)
        );
        let dpi = NodeKey::new(rect(), 2.0, 0, 1);
        // Другой ppp меняет и пиксельный прямоугольник — сначала это размер.
        assert!(matches!(
            decide(Some(&m), Some(&dpi), &far(), &node()),
            Decision::Redraw(Reason::RectChanged | Reason::PppChanged)
        ));
        let mut same_px = key(1);
        same_px.ppp_bits = 2.0f32.to_bits();
        assert_eq!(
            decide(Some(&m), Some(&same_px), &far(), &node()),
            Decision::Redraw(Reason::PppChanged)
        );
        let theme = NodeKey::new(rect(), 1.0, 1, 1);
        assert_eq!(
            decide(Some(&m), Some(&theme), &far(), &node()),
            Decision::Redraw(Reason::StyleChanged)
        );
        assert_eq!(
            decide(Some(&m), Some(&key(2)), &far(), &node()),
            Decision::Redraw(Reason::RevChanged)
        );
    }

    #[test]
    fn drag_input_popup_focus_and_animation_force_a_redraw() {
        let m = meta(1, false);
        let k = key(1);
        let f = |g: fn(&mut FrameFacts)| {
            let mut facts = far();
            g(&mut facts);
            decide(Some(&m), Some(&k), &facts, &node())
        };
        assert_eq!(f(|x| x.dragging = true), Decision::Redraw(Reason::Dragging));
        assert_eq!(f(|x| x.non_pointer_input = true), Decision::Redraw(Reason::Input));
        assert_eq!(f(|x| x.popup_open = true), Decision::Redraw(Reason::Popup));
        let focus = NodeFacts { focus_inside: true, ..node() };
        assert_eq!(
            decide(Some(&m), Some(&k), &far(), &focus),
            Decision::Redraw(Reason::Focus)
        );
        let anim = NodeFacts { animating: true, ..node() };
        assert_eq!(
            decide(Some(&m), Some(&k), &far(), &anim),
            Decision::Redraw(Reason::Animating)
        );
    }

    #[test]
    fn pointer_inside_or_within_the_margin_redraws() {
        let m = meta(1, false);
        let k = key(1);
        let at = |p: Pos2| {
            decide(
                Some(&m),
                Some(&k),
                &FrameFacts { pointer: Some(p), ..FrameFacts::default() },
                &node(),
            )
        };
        assert_eq!(at(pos2(150.0, 150.0)), Decision::Redraw(Reason::PointerInside));
        // 4 px снаружи — в пределах запаса (8 px): hover в egui отстаёт на кадр.
        assert_eq!(at(pos2(96.0, 150.0)), Decision::Redraw(Reason::PointerInside));
        assert_eq!(at(pos2(80.0, 150.0)), Decision::Replay);
    }

    #[test]
    fn leaving_the_node_redraws_once_to_clear_hover() {
        let mut cache: PanelCache<u32, ()> = PanelCache::default();
        let k = key(1);
        let inside = FrameFacts { pointer: Some(pos2(150.0, 150.0)), ..FrameFacts::default() };
        // Записали кадр, на котором указатель был внутри.
        cache.store(1, k, Vec::new(), Vec::new(), pointer_near(&inside, rect()));
        // Указатель ушёл: один раз перерисовать (egui погасит hover).
        assert_eq!(
            cache.lookup(&1, Some(&k), &far(), &node()),
            Decision::Redraw(Reason::PointerWasInside)
        );
        cache.store(1, k, Vec::new(), Vec::new(), pointer_near(&far(), rect()));
        assert_eq!(cache.lookup(&1, Some(&k), &far(), &node()), Decision::Replay);
    }

    #[test]
    fn cache_counts_replays_and_redraws_and_serves_parts() {
        let mut cache: PanelCache<u32, u8> = PanelCache::default();
        let k = key(1);
        assert_eq!(
            cache.lookup(&7, Some(&k), &far(), &node()),
            Decision::Redraw(Reason::NoEntry)
        );
        cache.store(7, k, vec![clipped(1.0)], vec![9, 8], false);
        assert_eq!(cache.lookup(&7, Some(&k), &far(), &node()), Decision::Replay);
        let (shapes, hits) = cache.replay_parts(&7).expect("запись");
        assert_eq!((shapes.len(), &*hits), (1, &[9u8, 8][..]));
        let s = cache.stats();
        assert_eq!((s.replays, s.redraws, s.stores), (1, 1, 1));
        assert!(s.bytes > 0);
    }

    fn clipped(x: f32) -> ClippedShape {
        ClippedShape {
            clip_rect: rect(),
            shape: Shape::rect_filled(
                Rect::from_min_size(pos2(x, 0.0), vec2(10.0, 10.0)),
                0.0,
                Color32::RED,
            ),
        }
    }

    #[test]
    fn budget_evicts_least_recently_used_but_keeps_the_fresh_entry() {
        let per = size_of::<ClippedShape>() * 4;
        let mut cache: PanelCache<u32, ()> = PanelCache::new(per * 2 + per / 2);
        let k = key(1);
        for id in 1..=3 {
            cache.store(id, k, vec![clipped(0.0); 4], Vec::new(), false);
            // Освежаем 1, чтобы жертвой стал 2.
            if id == 2 {
                assert_eq!(cache.lookup(&1, Some(&k), &far(), &node()), Decision::Replay);
            }
        }
        assert!(cache.contains(&1) && cache.contains(&3));
        assert!(!cache.contains(&2));
        assert_eq!(cache.stats().evictions, 1);
        assert!(cache.stats().bytes <= per * 2 + per / 2);
    }

    #[test]
    fn remove_and_clear_release_bytes() {
        let mut cache: PanelCache<u32, ()> = PanelCache::default();
        cache.store(1, key(1), vec![clipped(0.0)], Vec::new(), false);
        cache.store(2, key(1), vec![clipped(0.0)], Vec::new(), false);
        cache.remove(&1);
        assert!(!cache.contains(&1) && cache.contains(&2));
        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.stats().bytes, 0);
        // Повторная запись того же ключа не накапливает байты.
        cache.store(3, key(1), vec![clipped(0.0)], Vec::new(), false);
        let once = cache.stats().bytes;
        cache.store(3, key(2), vec![clipped(0.0)], Vec::new(), false);
        assert_eq!(cache.stats().bytes, once);
    }

    #[test]
    fn extra_data_travels_with_the_entry_and_retain_releases_bytes() {
        let mut cache: PanelCache<u32, (), (f32, f32)> = PanelCache::default();
        cache.store_with(1, key(1), vec![clipped(0.0)], Vec::new(), false, (3.0, 4.0));
        cache.store_with(2, key(1), vec![clipped(1.0)], Vec::new(), false, (5.0, 6.0));
        assert_eq!(cache.extra(&1), Some((3.0, 4.0)));
        assert_eq!(cache.extra(&9), None);
        let both = cache.stats().bytes;
        cache.retain(|k| *k != 1);
        assert!(!cache.contains(&1) && cache.contains(&2));
        assert!(cache.stats().bytes < both && cache.stats().bytes > 0);
        cache.retain(|_| false);
        assert_eq!((cache.len(), cache.stats().bytes), (0, 0));
    }

    // -- захват и воспроизведение: настоящий egui-проход -------------------------------------

    fn run_pass(
        ctx: &Context,
        ui_fn: impl FnMut(&mut Ui),
    ) -> Vec<ClippedShape> {
        let mut ui_fn = ui_fn;
        let out = ctx.run_ui(egui::RawInput::default(), |ui| ui_fn(ui));
        let shapes = out.shapes.clone();
        out.drop_without_applying_deltas();
        shapes
    }

    fn draw_content(ui: &mut Ui) {
        ui.label("заголовок");
        ui.add(egui::Button::new("кнопка"));
        // Размер фиксирован: содержимое, зависящее от остатка места, не переносимо по позиции.
        let r = Rect::from_min_size(ui.cursor().min, vec2(100.0, 30.0));
        ui.painter().rect_filled(r.shrink(2.0), 3.0, Color32::BLUE);
    }

    /// Воспроизведённый кадр даёт те же шейпы, что и честная отрисовка.
    #[test]
    fn replayed_shapes_equal_a_fresh_draw() {
        let ctx = Context::default();
        let mut captured: Vec<ClippedShape> = Vec::new();

        let fresh = run_pass(&ctx, |ui| {
            let mark = begin_capture(ui);
            draw_content(ui);
            finish_capture(ui.ctx(), mark, &mut captured);
        });
        assert!(!captured.is_empty(), "захват должен что-то записать");

        // Второй проход: вместо `draw_content` воспроизводим запись.
        let replayed = run_pass(&ctx, |ui| replay(ui, &captured));

        // Содержимое узла — хвост общего списка (до него может быть что-то из корня).
        let tail = |all: &[ClippedShape]| all[all.len() - captured.len()..].to_vec();
        assert_eq!(tail(&fresh), captured);
        assert_eq!(tail(&replayed), captured);
    }

    #[test]
    fn capture_only_takes_what_the_node_painted() {
        let ctx = Context::default();
        let mut captured = Vec::new();
        let all = run_pass(&ctx, |ui| {
            ui.label("до узла");
            let mark = begin_capture(ui);
            ui.painter()
                .rect_filled(Rect::from_min_size(pos2(1.0, 1.0), vec2(5.0, 5.0)), 0.0, Color32::GREEN);
            finish_capture(ui.ctx(), mark, &mut captured);
            ui.label("после узла");
        });
        assert_eq!(captured.len(), 1);
        assert!(all.len() > captured.len());
    }

    #[test]
    fn capture_buffer_is_reused_between_frames() {
        let ctx = Context::default();
        let mut buf: Vec<ClippedShape> = Vec::with_capacity(64);
        run_pass(&ctx, |ui| {
            let mark = begin_capture(ui);
            draw_content(ui);
            finish_capture(ui.ctx(), mark, &mut buf);
        });
        let cap = buf.capacity();
        run_pass(&ctx, |ui| {
            let mark = begin_capture(ui);
            draw_content(ui);
            finish_capture(ui.ctx(), mark, &mut buf);
        });
        assert_eq!(buf.capacity(), cap, "буфер записи не должен пересоздаваться");
    }

    /// Воспроизведение со сдвигом равно честной отрисовке на новой позиции.
    #[test]
    fn translated_replay_equals_a_fresh_draw_at_the_new_offset() {
        let ctx = Context::default();
        let mut captured: Vec<ClippedShape> = Vec::new();
        let mut clip = Rect::NOTHING;
        run_pass(&ctx, |ui| {
            let mark = begin_capture(ui);
            clip = mark.clip;
            draw_content(ui);
            finish_capture(ui.ctx(), mark, &mut captured);
        });
        let delta = vec2(0.0, 40.0);
        let fresh_shifted = run_pass(&ctx, |ui| {
            ui.add_space(40.0);
            draw_content(ui);
        });
        let replayed = run_pass(&ctx, |ui| replay_translated(ui, &captured, delta, clip));
        let n = captured.len();
        assert!(
            replayed[replayed.len() - n..] == fresh_shifted[fresh_shifted.len() - n..],
            "сдвинутое воспроизведение расходится с честной отрисовкой"
        );
    }

    /// Область просмотра на момент воспроизведения может отличаться от записанной.
    #[test]
    fn replay_uses_the_current_viewport_for_shapes_drawn_under_the_old_one() {
        let ctx = Context::default();
        let mut captured: Vec<ClippedShape> = Vec::new();
        let mut clip = Rect::NOTHING;
        run_pass(&ctx, |ui| {
            let mark = begin_capture(ui);
            clip = mark.clip;
            draw_content(ui);
            finish_capture(ui.ctx(), mark, &mut captured);
        });
        let new_viewport = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0));
        let replayed = run_pass(&ctx, |ui| {
            ui.set_clip_rect(new_viewport);
            replay_translated(ui, &captured, vec2(0.0, 25.0), clip)
        });
        let n = captured.len();
        assert!(replayed[replayed.len() - n..].iter().all(|s| s.clip_rect == new_viewport));
    }

    #[test]
    fn only_nodes_fully_inside_the_clip_rect_are_recordable() {
        let ctx = Context::default();
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_clip_rect(Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0)));
            assert!(fully_visible(ui, Rect::from_min_size(pos2(10.0, 10.0), vec2(50.0, 50.0))));
            assert!(!fully_visible(ui, Rect::from_min_size(pos2(60.0, 60.0), vec2(80.0, 80.0))));
        });
        out.drop_without_applying_deltas();
    }

    #[test]
    fn frame_facts_ignore_wheel_and_touch_but_not_keys_or_clicks() {
        let facts = |events: Vec<Event>| {
            let ctx = Context::default();
            let mut f = None;
            let out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| f = Some(read_frame_facts(ui.ctx(), false)),
            );
            out.drop_without_applying_deltas();
            f.unwrap()
        };
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -10.0),
            modifiers: Default::default(),
            phase: egui::TouchPhase::Move,
        };
        assert!(!facts(vec![Event::PointerMoved(pos2(1.0, 1.0)), wheel]).non_pointer_input);
        let key = Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        assert!(facts(vec![key]).non_pointer_input);
        let click = Event::PointerButton {
            pos: pos2(1.0, 1.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        };
        assert!(facts(vec![click]).non_pointer_input);
        assert!(facts(vec![Event::PointerMoved(pos2(3.0, 4.0))]).pointer == Some(pos2(3.0, 4.0)));
    }
}
