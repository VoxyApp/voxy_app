//! Мир dock-а: корневое и вложенные пространства, единая сессия перетаскивания, зоны кадра и
//! очередь операций. Все изменения раскладки проходят через [`DockWorld::apply`].

use std::collections::BTreeMap;
use std::rc::Rc;

use egui::Color32;
use egui::FontId;
use egui::Rect;
use rustc_hash::FxHashMap;
use voxy_common::components::text::VoxyTextCache;
use voxy_common::str::SharedStr;

use crate::caps::*;
use crate::ids::*;
use crate::ops::*;
use crate::panel_cache::{CacheStats, FrameFacts, PanelCache};
use crate::payload::*;
use crate::tree::*;

#[derive(Clone, Copy, Debug)]
pub struct DockConfig {
    /// Защита от бесконечной рекурсии. По умолчанию 3.
    pub max_embed_depth: u8,
    pub style: DockStyle,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            max_embed_depth: 3,
            style: DockStyle::default(),
        }
    }
}

/// Оформление карточек и зазоров: единое для всех панелей, компоненты рисуют только содержимое.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockStyle {
    /// Видимый зазор между соседними панелями. Он же разделитель.
    pub gap: f32,
    /// Ширина зоны ресайза поперёк зазора (может быть шире самого зазора).
    pub resize_hit: f32,
    /// Скругление карточки панели.
    pub radius: u8,
    /// Внутренний отступ карточки компонента с собственной шапкой.
    pub padding: f32,
}

impl Default for DockStyle {
    fn default() -> Self {
        Self {
            gap: 6.0,
            resize_hit: 10.0,
            radius: 10,
            padding: 8.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpaceOwner {
    Root,
    /// Вложенное пространство слота компонента-хозяина.
    Host {
        component: ComponentId,
        slot: SlotName,
    },
}

#[derive(Clone, Debug)]
pub struct Space {
    pub owner: SpaceOwner,
    pub tree: DockTree,
}

/// Зона, зарегистрированная в этом кадре. Регистрируют и панели (края/центр), и слоты хозяев.
#[derive(Clone, Copy, Debug)]
pub struct HitRegion {
    pub rect: Rect,
    /// Глубина вложенности: вложенное пространство всегда «над» внешним.
    pub depth: u8,
    pub kind: HitKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HitKind {
    PanelEdges { space: SpaceId, near: ComponentId },
    Slot { host: ComponentId, slot: SlotName },
}

/// Сессия перетаскивания: одна на весь мир, поэтому тащить можно из любого пространства в любое.
#[derive(Clone, Debug)]
pub struct DragSession {
    pub payload: DragPayload,
    /// Пространство-источник (`None` — не компонент).
    pub source: Option<SpaceId>,
    pub source_rect: Rect,
    pub title: SharedStr,
}

/// Режим кэша геометрии панелей.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PanelCacheMode {
    /// Кэш выключен: каждый кадр вызывается `ComponentBehavior::ui`.
    Off,
    /// Решения считаются, но `ui` вызывается всегда; при решении «воспроизвести» свежая
    /// геометрия сравнивается с сохранённой (расхождения — в [`DockWorld::panel_shadow_mismatches`]).
    Shadow,
    /// Воспроизведение включено.
    #[default]
    On,
}

/// Расхождение в режиме `Shadow`: сохранённая геометрия панели отличается от свежей, значит
/// ревизия компонента не учла что-то из того, от чего зависит его вид.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowMismatch {
    pub component: ComponentRef,
    pub saved_shapes: usize,
    pub fresh_shapes: usize,
    /// Индекс первой отличающейся фигуры (`None` — отличается только длина).
    pub first_diff: Option<usize>,
    pub saved_kind: &'static str,
    pub fresh_kind: &'static str,
}

/// Сколько расхождений хранится до `take_shadow_log`.
const SHADOW_LOG_CAP: usize = 64;

pub struct DockWorld {
    pub(crate) spaces: BTreeMap<SpaceId, Space>,
    root: SpaceId,
    next_space: u32,
    next_component: u32,
    embeds: FxHashMap<(ComponentId, SlotName), SpaceId>,
    anchors: FxHashMap<Anchor, ComponentId>,
    caps: Rc<CapsTable>,
    pub config: DockConfig,
    pub(crate) drag: Option<DragSession>,
    pub(crate) hits: Vec<HitRegion>,
    pub(crate) preview: Option<DropPreview>,
    pending: Vec<DockOp>,
    pub(crate) events: Vec<DockEvent>,
    pub(crate) drag_candidates: Vec<usize>,
    errors: Vec<(DockOp, DropError)>,

    pub(crate) title_caches: FxHashMap<ComponentId, VoxyTextCache>,
    pub(crate) drag_title_cache: VoxyTextCache,
    pub(crate) preview_hint_cache: VoxyTextCache,
    pub(crate) close_glyph_cache: VoxyTextCache,
    pub(crate) pop_glyph_cache: VoxyTextCache,

    pub(crate) panel_cache: PanelCache<ComponentId, HitRegion>,
    pub(crate) panel_mode: PanelCacheMode,
    pub(crate) panel_facts: Option<(u64, FrameFacts)>,
    pub(crate) capture_buf: Vec<egui::epaint::ClippedShape>,
    pub(crate) shadow_mismatches: u64,
    pub(crate) shadow_log: Vec<ShadowMismatch>,
}

impl DockWorld {
    pub fn new(config: DockConfig, caps: Rc<CapsTable>) -> Self {
        let root = SpaceId::ROOT;
        let mut spaces = BTreeMap::new();
        spaces.insert(
            root,
            Space {
                owner: SpaceOwner::Root,
                tree: DockTree::new(),
            },
        );
        Self {
            spaces,
            root,
            next_space: 1,
            next_component: 1,
            embeds: FxHashMap::default(),
            anchors: FxHashMap::default(),
            caps,
            config,
            drag: None,
            hits: Vec::new(),
            preview: None,
            pending: Vec::new(),
            events: Vec::new(),
            errors: Vec::new(),

            drag_candidates: Vec::with_capacity(16),

            title_caches: FxHashMap::default(),
            drag_title_cache: VoxyTextCache::new(
                SharedStr::EMPTY,
                FontId::proportional(13.0),
                Color32::PLACEHOLDER,
            ),
            preview_hint_cache: VoxyTextCache::new(
                SharedStr::EMPTY,
                FontId::proportional(14.0),
                Color32::PLACEHOLDER,
            ),
            close_glyph_cache: VoxyTextCache::new(
                SharedStr::from_static("×"),
                FontId::proportional(13.0),
                Color32::PLACEHOLDER,
            ),
            pop_glyph_cache: VoxyTextCache::new(
                SharedStr::from_static("↗"),
                FontId::proportional(12.0),
                Color32::PLACEHOLDER,
            ),

            panel_cache: PanelCache::default(),
            panel_mode: PanelCacheMode::default(),
            panel_facts: None,
            capture_buf: Vec::with_capacity(256),
            shadow_mismatches: 0,
            shadow_log: Vec::new(),
        }
    }

    pub fn root_space(&self) -> SpaceId {
        self.root
    }

    pub fn root(&mut self) -> SpaceHandle<'_> {
        let space = self.root;
        SpaceHandle { world: self, space }
    }

    /// Ручка на существующий компонент.
    pub fn node(&mut self, id: ComponentId) -> Option<NodeHandle<'_>> {
        self.component(id)?;
        Some(NodeHandle { world: self, id })
    }

    pub fn space(&mut self, id: SpaceId) -> SpaceHandle<'_> {
        SpaceHandle {
            world: self,
            space: id,
        }
    }

    pub fn tree(&self, id: SpaceId) -> Option<&DockTree> {
        self.spaces.get(&id).map(|s| &s.tree)
    }

    pub fn owner(&self, id: SpaceId) -> Option<SpaceOwner> {
        self.spaces.get(&id).map(|s| s.owner)
    }

    pub fn space_ids(&self) -> Vec<SpaceId> {
        self.spaces.keys().copied().collect()
    }

    /// Все компоненты всех пространств (корень первым).
    pub fn components(&self) -> Vec<Component> {
        self.spaces
            .values()
            .flat_map(|s| s.tree.components())
            .collect()
    }

    pub fn component(&self, id: ComponentId) -> Option<Component> {
        self.spaces.values().find_map(|s| s.tree.get(id))
    }

    pub fn space_of(&self, id: ComponentId) -> Option<SpaceId> {
        self.spaces
            .iter()
            .find(|(_, s)| s.tree.contains(id))
            .map(|(sid, _)| *sid)
    }

    /// Первый компонент с таким типом/параметром.
    pub fn find(&self, r: ComponentRef) -> Option<ComponentId> {
        self.spaces
            .values()
            .find_map(|s| s.tree.find_ref(r))
            .map(|c| c.id)
    }

    pub fn anchor(&self, name: Anchor) -> Option<ComponentId> {
        self.anchors
            .get(&name)
            .copied()
            .filter(|id| self.component(*id).is_some())
    }

    pub fn embed_space(&self, host: ComponentId, slot: SlotName) -> Option<SpaceId> {
        self.embeds.get(&(host, slot)).copied()
    }

    /// Вложенные пространства хозяина (по имени слота).
    pub fn embed_spaces_of(&self, host: ComponentId) -> Vec<(SlotName, SpaceId)> {
        let mut out: Vec<_> = self
            .embeds
            .iter()
            .filter(|((h, _), _)| *h == host)
            .map(|((_, slot), sp)| (*slot, *sp))
            .collect();
        out.sort_by_key(|(slot, _)| slot.0);
        out
    }

    pub fn depth_of(&self, space: SpaceId) -> u8 {
        match self.owner(space) {
            Some(SpaceOwner::Host { component, .. }) => self
                .space_of(component)
                .map_or(1, |s| self.depth_of(s).saturating_add(1)),
            _ => 0,
        }
    }

    /// Режим кэша геометрии панелей (по умолчанию включён, но кэшируются только компоненты,
    /// которые вернули ревизию из [`ComponentBehavior::dirty_rev`](crate::behavior::ComponentBehavior::dirty_rev)).
    pub fn set_panel_cache_mode(&mut self, mode: PanelCacheMode) {
        self.panel_mode = mode;
        if mode == PanelCacheMode::Off {
            self.panel_cache.clear();
        }
    }

    pub fn panel_cache_mode(&self) -> PanelCacheMode {
        self.panel_mode
    }

    pub fn panel_cache_stats(&self) -> CacheStats {
        self.panel_cache.stats()
    }

    /// Сколько раз в режиме `Shadow` сохранённая геометрия отличалась от свежей.
    pub fn panel_shadow_mismatches(&self) -> u64 {
        self.shadow_mismatches
    }

    /// Забрать журнал расхождений режима `Shadow` (не больше 64 записей между вызовами).
    pub fn take_shadow_log(&mut self) -> Vec<ShadowMismatch> {
        std::mem::take(&mut self.shadow_log)
    }

    pub(crate) fn record_shadow_mismatch(&mut self, m: ShadowMismatch) {
        self.shadow_mismatches += 1;
        if self.shadow_log.len() < SHADOW_LOG_CAP {
            self.shadow_log.push(m);
        }
    }

    /// Сбросить кэш геометрии (смена шрифтов, языка и прочее, чего нет в ключе узла).
    pub fn invalidate_panel_cache(&mut self) {
        self.panel_cache.clear();
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn hits(&self) -> &[HitRegion] {
        &self.hits
    }

    pub fn preview(&self) -> Option<&DropPreview> {
        self.preview.as_ref()
    }

    pub fn drag_session(&self) -> Option<&DragSession> {
        self.drag.as_ref()
    }

    pub fn start_drag(&mut self, session: DragSession) {
        self.drag = Some(session);
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
        self.preview = None;
    }

    pub(crate) fn caps_for(&self, ty: ComponentType) -> Result<Caps, DropError> {
        self.caps.get(ty).ok_or(DropError::UnknownType)
    }

    pub(crate) fn caps_or_default(&self, ty: ComponentType) -> Caps {
        self.caps.get(ty).unwrap_or_default()
    }

    pub(crate) fn begin_frame(&mut self) {
        self.hits.clear();
        self.preview = None;
    }

    pub(crate) fn register_hit(&mut self, region: HitRegion) {
        self.hits.push(region);
    }

    pub(crate) fn take_space(&mut self, id: SpaceId) -> Option<Space> {
        self.spaces.remove(&id)
    }

    pub(crate) fn put_space(&mut self, id: SpaceId, space: Space) {
        self.spaces.insert(id, space);
    }

    /// Поставить операцию в очередь (из `ui()` компонента). Применится в конце кадра.
    pub fn defer(&mut self, op: DockOp) {
        self.pending.push(op);
    }

    pub fn take_events(&mut self) -> Vec<DockEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn take_errors(&mut self) -> Vec<(DockOp, DropError)> {
        std::mem::take(&mut self.errors)
    }

    /// Применить очередь отложенных операций.
    pub fn flush(&mut self) {
        let ops = std::mem::take(&mut self.pending);
        let mut created = Vec::new();
        for op in ops {
            if let Err(e) = self.apply_with(op.clone(), &mut created) {
                self.errors.push((op, e));
            }
        }
    }

    /// Пространство слота создаётся лениво при первом показе хозяина.
    pub fn ensure_embed_space(&mut self, host: ComponentId, slot: SlotName) -> SpaceId {
        if let Some(&id) = self.embeds.get(&(host, slot)) {
            return id;
        }
        let id = SpaceId(self.next_space);
        self.next_space += 1;
        self.spaces.insert(
            id,
            Space {
                owner: SpaceOwner::Host {
                    component: host,
                    slot,
                },
                tree: DockTree::new(),
            },
        );
        self.embeds.insert((host, slot), id);
        id
    }

    /// Хозяин закрыт: вложенные компоненты уходят в корневое пространство вкладками.
    fn release_children(&mut self, host: ComponentId, events: &mut Vec<DockEvent>) {
        for (slot, space_id) in self.embed_spaces_of(host) {
            self.embeds.remove(&(host, slot));
            let Some(space) = self.spaces.remove(&space_id) else {
                continue;
            };
            for comp in space.tree.components() {
                if let Some(root) = self.spaces.get_mut(&self.root) {
                    root.tree.push_tab(comp);
                }
                events.push(DockEvent::Released {
                    host,
                    slot,
                    id: comp.id,
                });
            }
        }
    }

    /// Закрыть всё и вернуться к пустому корню (перед `apply_layout`).
    pub fn clear(&mut self) {
        self.panel_cache.clear();
        let ids: Vec<_> = self.components().iter().map(|c| c.id).collect();
        for id in ids {
            self.events.push(DockEvent::Closed { id });
        }
        self.spaces.retain(|id, _| *id == self.root);
        if let Some(root) = self.spaces.get_mut(&self.root) {
            root.tree = DockTree::new();
        }
        self.title_caches.clear();
        self.embeds.clear();
        self.anchors.clear();
        self.drag = None;
        self.pending.clear();
    }

    pub(crate) fn set_anchor(&mut self, name: Option<Anchor>, id: ComponentId) {
        if let Some(name) = name {
            self.anchors.insert(name, id);
        }
    }

    pub(crate) fn anchor_of(&self, id: ComponentId) -> Option<Anchor> {
        let mut names: Vec<_> = self
            .anchors
            .iter()
            .filter(|(_, v)| **v == id)
            .map(|(k, _)| *k)
            .collect();
        names.sort();
        names.into_iter().next()
    }

    pub fn apply(&mut self, op: DockOp) -> Result<OpOutcome, DropError> {
        let mut created = Vec::new();
        self.apply_with(op, &mut created)
    }

    /// Применить пакет; неприменимые шаги не роняют остальные.
    pub fn apply_all(&mut self, ops: &[DockOp]) -> LayoutReport {
        let mut created = Vec::new();
        let mut report = LayoutReport::default();
        for op in ops {
            match self.apply_with(op.clone(), &mut created) {
                Ok(out) => {
                    if let (true, Some(id)) = (op.creates(), out.created) {
                        report.created.push(id);
                    }
                }
                Err(e) => report.skipped.push((op.clone(), e)),
            }
        }
        report
    }

    fn apply_with(
        &mut self,
        op: DockOp,
        created: &mut Vec<Option<ComponentId>>,
    ) -> Result<OpOutcome, DropError> {
        let creates = op.creates();
        let result = self.apply_inner(op, created);
        if creates {
            created.push(result.as_ref().ok().and_then(|o| o.created));
        }
        if let Ok(out) = &result {
            self.events.extend(out.events.iter().copied());
        }
        result
    }

    fn resolve(
        &self,
        target: Target,
        created: &[Option<ComponentId>],
    ) -> Result<ComponentId, DropError> {
        let id = match target {
            Target::Id(id) => Some(id),
            Target::Ref(r) => self.find(r),
            Target::Anchor(a) => self.anchors.get(&a).copied(),
            Target::Created(k) => created.get(k).copied().flatten(),
            Target::Root(_) => None,
        };
        id.filter(|id| self.component(*id).is_some())
            .ok_or(DropError::UnknownTarget)
    }

    fn new_component(&mut self, r: ComponentRef) -> Component {
        let id = ComponentId(self.next_component);
        self.next_component += 1;
        Component { id, r#ref: r }
    }

    fn tree_mut(&mut self, space: SpaceId) -> Result<&mut DockTree, DropError> {
        self.spaces
            .get_mut(&space)
            .map(|s| &mut s.tree)
            .ok_or(DropError::UnknownTarget)
    }

    fn apply_inner(
        &mut self,
        op: DockOp,
        created: &[Option<ComponentId>],
    ) -> Result<OpOutcome, DropError> {
        // Любая перестройка дерева (в т.ч. вложенных пространств) — сброс геометрии панелей.
        self.panel_cache.clear();
        match op {
            DockOp::Tab { space, comp, name } => self.op_tab(space, comp, name),
            DockOp::Split {
                of,
                scope,
                edge,
                comp,
                ratio,
                name,
            } => self.op_split(of, scope, edge, comp, ratio, name, created),
            DockOp::Stack { of, comp, name } => {
                self.op_split(of, Scope::Panel, Edge::Center, comp, 0.5, name, created)
            }
            DockOp::Embed {
                host,
                slot,
                comp,
                name,
            } => self.op_embed(host, slot, comp, name, created),
            DockOp::Move { what, to } => self.op_move(what, to, created),
            DockOp::Close { what } => {
                let id = self.resolve(what, created)?;
                self.op_close(id)
            }
            DockOp::Focus { what } => {
                let id = self.resolve(what, created)?;
                self.focus_id(id);
                Ok(OpOutcome::default())
            }
            DockOp::SetRatio { of, scope, ratios } => {
                let id = self.resolve(of, created)?;
                let space = self.space_of(id).ok_or(DropError::UnknownTarget)?;
                if self.tree_mut(space)?.set_ratios(id, scope, &ratios) {
                    Ok(OpOutcome::default())
                } else {
                    Err(DropError::UnknownTarget)
                }
            }
        }
    }

    fn found(id: ComponentId) -> OpOutcome {
        OpOutcome {
            created: Some(id),
            events: Vec::new(),
        }
    }

    fn existing_singleton(&mut self, r: ComponentRef, caps: &Caps) -> Option<ComponentId> {
        if !caps.singleton {
            return None;
        }
        let existing = self.find(r)?;
        self.focus_id(existing);
        Some(existing)
    }

    fn op_tab(
        &mut self,
        space: SpaceId,
        r: ComponentRef,
        name: Option<Anchor>,
    ) -> Result<OpOutcome, DropError> {
        let caps = self.caps_for(r.ty)?;
        if let Some(existing) = self.existing_singleton(r, &caps) {
            return Ok(Self::found(existing));
        }
        self.check_space_accepts(space, r, None)?;
        let comp = self.new_component(r);
        self.tree_mut(space)?.push_tab(comp);
        self.set_anchor(name, comp.id);
        Ok(self.created_in(space, comp.id))
    }

    fn created_in(&self, space: SpaceId, id: ComponentId) -> OpOutcome {
        let mut events = Vec::new();
        if let Some(SpaceOwner::Host { component, slot }) = self.owner(space) {
            events.push(DockEvent::Embedded {
                host: component,
                slot,
                id,
            });
        }
        OpOutcome {
            created: Some(id),
            events,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn op_split(
        &mut self,
        of: Target,
        scope: Scope,
        edge: Edge,
        r: ComponentRef,
        ratio: f32,
        name: Option<Anchor>,
        created: &[Option<ComponentId>],
    ) -> Result<OpOutcome, DropError> {
        let caps = self.caps_for(r.ty)?;
        if let Some(existing) = self.existing_singleton(r, &caps) {
            return Ok(Self::found(existing));
        }
        if let Target::Root(space) = of {
            self.check_space_accepts(space, r, None)?;
            let comp = self.new_component(r);
            let tree = self.tree_mut(space)?;
            if edge == Edge::Center {
                tree.push_tab(comp);
            } else {
                tree.split_root(edge, comp, ratio);
            }
            self.set_anchor(name, comp.id);
            return Ok(self.created_in(space, comp.id));
        }
        let near = self.resolve(of, created)?;
        let space = self.space_of(near).ok_or(DropError::UnknownTarget)?;
        self.check_space_accepts(space, r, None)?;
        let comp = self.new_component(r);
        if !self
            .tree_mut(space)?
            .split_beside(near, scope, edge, comp, ratio)
        {
            return Err(DropError::UnknownTarget);
        }
        self.set_anchor(name, comp.id);
        Ok(self.created_in(space, comp.id))
    }

    fn op_embed(
        &mut self,
        host: Target,
        slot: SlotName,
        r: ComponentRef,
        name: Option<Anchor>,
        created: &[Option<ComponentId>],
    ) -> Result<OpOutcome, DropError> {
        let host_id = self.resolve(host, created)?;
        let host_comp = self.component(host_id).ok_or(DropError::UnknownTarget)?;
        let caps = self.caps_for(r.ty)?;
        if caps.singleton
            && let Some(existing) = self.find(r)
            && let (Some(sp), Some(target)) =
                (self.space_of(existing), self.embed_space(host_id, slot))
            && sp == target
        {
            self.focus_id(existing);
            return Ok(Self::found(existing));
        }
        self.check_embed(r, None, &host_comp, slot)?;
        self.evict_for_slot(host_id, slot);
        let space = self.ensure_embed_space(host_id, slot);
        let comp = self.new_component(r);
        self.tree_mut(space)?.push_tab(comp);
        self.set_anchor(name, comp.id);
        Ok(self.created_in(space, comp.id))
    }

    /// Политика `Replace`: освобождает место в полном слоте, отправляя прежних жильцов
    /// вкладками в root. Для остальных политик ничего не делает.
    fn evict_for_slot(&mut self, host: ComponentId, slot: SlotName) {
        let Some(host_comp) = self.component(host) else {
            return;
        };
        let Ok(caps) = self.caps_for(host_comp.ty()) else {
            return;
        };
        let Some(spec) = caps.slot(slot).copied() else {
            return;
        };
        let (DropPolicy::Replace, Some(max)) = (spec.policy, spec.max_children) else {
            return;
        };
        let Some(space) = self.embed_space(host, slot) else {
            return;
        };
        let root = self.root_space();
        loop {
            let occupants = self.tree(space).map(|t| t.components()).unwrap_or_default();
            if occupants.len() < max.max(1) {
                break;
            }
            let Some(old) = occupants.first().copied() else {
                break;
            };
            let Ok((_, comp)) = self.detach(old.id) else {
                break;
            };
            if let Ok(tree) = self.tree_mut(root) {
                tree.push_tab(comp);
            }
            self.events.push(DockEvent::Moved {
                id: old.id,
                to: root,
            });
        }
    }

    fn detach(&mut self, id: ComponentId) -> Result<(SpaceId, Component), DropError> {
        let space = self.space_of(id).ok_or(DropError::UnknownTarget)?;
        let comp = self
            .tree(space)
            .and_then(|t| t.get(id))
            .ok_or(DropError::UnknownTarget)?;
        self.tree_mut(space)?.remove(id);
        Ok((space, comp))
    }

    fn op_move(
        &mut self,
        what: Target,
        to: MoveTo,
        created: &[Option<ComponentId>],
    ) -> Result<OpOutcome, DropError> {
        let id = self.resolve(what, created)?;
        let comp = self.component(id).ok_or(DropError::UnknownTarget)?;

        enum Dest {
            Edge {
                near: ComponentId,
                edge: Edge,
                ratio: f32,
            },
            Slot {
                host: ComponentId,
                slot: SlotName,
            },
            Space(SpaceId),
        }
        let (dest, to_space) = match to {
            MoveTo::Edge { near, edge, ratio } => {
                let near_id = self.resolve(near, created)?;
                if near_id == id {
                    return Err(DropError::SelfTarget);
                }
                let sp = self.space_of(near_id).ok_or(DropError::UnknownTarget)?;
                self.check_space_accepts(sp, comp.r#ref, Some(id))?;
                (
                    Dest::Edge {
                        near: near_id,
                        edge,
                        ratio,
                    },
                    sp,
                )
            }
            MoveTo::Slot { host, slot } => {
                let host_id = self.resolve(host, created)?;
                let host_comp = self.component(host_id).ok_or(DropError::UnknownTarget)?;
                self.check_embed(comp.r#ref, Some(id), &host_comp, slot)?;
                let sp = self.embed_space(host_id, slot).unwrap_or(SpaceId(u32::MAX));
                (
                    Dest::Slot {
                        host: host_id,
                        slot,
                    },
                    sp,
                )
            }
            MoveTo::Space { space } => {
                if !self.spaces.contains_key(&space) {
                    return Err(DropError::UnknownTarget);
                }
                self.check_space_accepts(space, comp.r#ref, Some(id))?;
                (Dest::Space(space), space)
            }
        };

        let (from, comp) = self.detach(id)?;
        let to_space = match dest {
            Dest::Edge { near, edge, ratio } => {
                let ok = if edge == Edge::Center {
                    self.tree_mut(to_space)?.stack_with(near, comp)
                } else {
                    self.tree_mut(to_space)?
                        .split_beside(near, Scope::Panel, edge, comp, ratio)
                };
                if !ok {
                    self.tree_mut(from)?.push_tab(comp);
                    return Err(DropError::UnknownTarget);
                }
                to_space
            }
            Dest::Slot { host, slot } => {
                self.evict_for_slot(host, slot);
                let sp = self.ensure_embed_space(host, slot);
                self.tree_mut(sp)?.push_tab(comp);
                sp
            }
            Dest::Space(space) => {
                self.tree_mut(space)?.push_tab(comp);
                space
            }
        };

        let mut events = vec![DockEvent::Moved { id, to: to_space }];
        if from != to_space {
            if let Some(SpaceOwner::Host { component, slot }) = self.owner(from) {
                events.push(DockEvent::Released {
                    host: component,
                    slot,
                    id,
                });
            }
            if let Some(SpaceOwner::Host { component, slot }) = self.owner(to_space) {
                events.push(DockEvent::Embedded {
                    host: component,
                    slot,
                    id,
                });
            }
        }
        Ok(OpOutcome {
            created: Some(id),
            events,
        })
    }

    fn op_close(&mut self, id: ComponentId) -> Result<OpOutcome, DropError> {
        let comp = self.component(id).ok_or(DropError::UnknownTarget)?;
        if !self.caps_or_default(comp.ty()).closable {
            return Err(DropError::NotClosable);
        }
        let mut events = Vec::new();
        self.release_children(id, &mut events);
        let space = self.space_of(id).ok_or(DropError::UnknownTarget)?;
        self.tree_mut(space)?.remove(id);
        self.anchors.retain(|_, v| *v != id);
        self.title_caches.remove(&id);
        self.panel_cache.remove(&id);
        events.push(DockEvent::Closed { id });
        Ok(OpOutcome {
            created: None,
            events,
        })
    }

    /// Активировать вкладку и всех хозяев по цепочке вложенности, чтобы компонент был виден.
    pub(crate) fn focus_id(&mut self, id: ComponentId) {
        let mut current = id;
        while let Some(space) = self.space_of(current) {
            if let Some(s) = self.spaces.get_mut(&space) {
                s.tree.activate(current);
            }
            match self.owner(space) {
                Some(SpaceOwner::Host { component, .. }) => current = component,
                _ => break,
            }
        }
    }
}
