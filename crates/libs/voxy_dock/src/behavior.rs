//! Поведения компонентов (`&self` без состояния) и контекст отрисовки `ComponentCx`.

use std::rc::Rc;

use egui::{Align2, CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use rustc_hash::FxHashMap;
use voxy_common::str::SharedStr;

use crate::caps::*;
use crate::ids::*;
use crate::ops::*;
use crate::payload::*;
use crate::render::render_space;
use crate::world::*;

/// Буфер исходящих событий (для шины/приложения).
pub trait Outbox {
    fn push_event(&mut self, ev: DockEvent);
}

impl Outbox for Vec<DockEvent> {
    fn push_event(&mut self, ev: DockEvent) {
        self.push(ev);
    }
}

/// Окружение кадра: мир, реестр поведений, пользовательское состояние `S` и буфер событий.
pub struct Env<'a, S> {
    pub world: &'a mut DockWorld,
    pub registry: &'a ComponentRegistry<S>,
    pub state: &'a mut S,
    pub out: &'a mut dyn Outbox,
    pub depth: u8,
}

/// Контекст конкретного компонента во время `ComponentBehavior::ui`.
pub struct ComponentCx<'a, 'b, S> {
    pub env: &'a mut Env<'b, S>,
    pub host: Component,
    pub presentation: Presentation,
}

pub struct EmbedResponse {
    pub children: usize,
}

impl<S> ComponentCx<'_, '_, S> {
    pub fn state(&mut self) -> &mut S {
        &mut *self.env.state
    }

    pub fn host(&self) -> Component {
        self.host
    }

    pub fn depth(&self) -> u8 {
        self.env.depth
    }

    pub fn drag_source(
        &mut self,
        response: &Response,
        payload: DragPayload,
        title: impl Into<SharedStr>,
    ) {
        if response.drag_started() && self.env.world.drag.is_none() {
            self.env.world.drag = Some(DragSession {
                payload,
                source: None,
                source_rect: response.rect,
                title: title.into(),
            });
        }
    }

    /// Область встраивания: внутри рисуется вложенная dock-панель.
    pub fn embed(&mut self, ui: &mut Ui, slot: SlotName) -> EmbedResponse {
        let host_id = self.host.id;
        let rect = ui.available_rect_before_wrap();
        self.env.world.register_hit(HitRegion {
            rect,
            depth: self.env.depth,
            kind: HitKind::Slot {
                host: host_id,
                slot,
            },
        });

        let space = self.env.world.ensure_embed_space(host_id, slot);
        let children = self
            .env
            .world
            .tree(space)
            .map_or(0, |t| t.components().len());

        if children == 0 {
            if let Some(spec) = self
                .env
                .world
                .caps_or_default(self.host.ty())
                .slot(slot)
                .copied()
                && let SlotKind::Embed {
                    empty: EmptyBehavior::Placeholder(text),
                    ..
                } = spec.kind
            {
                let visuals = ui.visuals();
                ui.painter().rect_stroke(
                    rect.shrink(4.0),
                    CornerRadius::same(6),
                    Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(12.5),
                    visuals.weak_text_color(),
                );
            }
            ui.allocate_rect(rect, Sense::hover());
            return EmbedResponse { children: 0 };
        }

        self.env.depth = self.env.depth.saturating_add(1);
        render_space(ui, space, self.env);
        self.env.depth = self.env.depth.saturating_sub(1);
        EmbedResponse { children }
    }

    /// Область-приёмник (без собственного дерева): регистрирует зону drop-а.
    pub fn drop_area(&mut self, _ui: &mut Ui, slot: SlotName, rect: Rect) {
        self.env.world.register_hit(HitRegion {
            rect,
            depth: self.env.depth,
            kind: HitKind::Slot {
                host: self.host.id,
                slot,
            },
        });
    }

    /// Отложить операцию раскладки до конца кадра (`DockWorld::flush`).
    pub fn defer(&mut self, op: DockOp) {
        self.env.world.defer(op);
    }

    /// Вынести встроенный компонент вкладкой в корневое пространство.
    pub fn pop_out_to_root(&mut self) {
        let root = self.env.world.root_space();
        self.env.world.defer(DockOp::Move {
            what: Target::Id(self.host.id),
            to: MoveTo::Space { space: root },
        });
    }
}

/// Поведение типа компонента. Без состояния (`&self`): данные живут в `S`.
pub trait ComponentBehavior<S> {
    fn ty(&self) -> ComponentType;
    fn caps(&self) -> Caps;
    fn title(&self, c: &Component, state: &S) -> SharedStr;
    fn ui(&self, ui: &mut Ui, c: &mut Component, cx: &mut ComponentCx<'_, '_, S>);

    /// Ревизия данных, от которых зависит вид компонента. Если она не изменилась, `rect`,
    /// тема и DPI те же, а указатель далеко и ввода нет, док воспроизводит сохранённую
    /// геометрию вместо вызова [`ui`](Self::ui).
    ///
    /// `None` (по умолчанию) — «не умею сообщать ревизию»: компонент не кэшируется. Компонент,
    /// чей вид зависит от времени или анимации, обязан менять ревизию вместе с видом.
    fn dirty_rev(&self, _c: &Component, _state: &S) -> Option<u64> {
        None
    }

    fn on_dock_event(
        &self,
        _c: &Component,
        _ev: &DockEvent,
        _state: &mut S,
        _out: &mut dyn Outbox,
    ) {
    }
}

pub struct ComponentRegistry<S> {
    map: FxHashMap<ComponentType, Rc<dyn ComponentBehavior<S>>>,
}

impl<S> Default for ComponentRegistry<S> {
    fn default() -> Self {
        Self {
            map: FxHashMap::default(),
        }
    }
}

impl<S> ComponentRegistry<S> {
    pub fn register(&mut self, b: Rc<dyn ComponentBehavior<S>>) {
        self.map.insert(b.ty(), b);
    }

    pub fn get(&self, ty: ComponentType) -> Option<Rc<dyn ComponentBehavior<S>>> {
        self.map.get(&ty).cloned()
    }

    /// Построить чистую таблицу возможностей `CapsTable` из зарегистрированных поведений.
    pub fn caps_table(&self) -> Rc<CapsTable> {
        let mut table = CapsTable::default();
        for (ty, b) in &self.map {
            table.insert(*ty, b.caps());
        }
        Rc::new(table)
    }
}

/// Сделать любой виджет источником перетаскивания не-компонента (пользователь, файл, сообщение).
pub fn drag_source(
    world: &mut DockWorld,
    response: &Response,
    payload: DragPayload,
    title: impl Into<SharedStr>,
) {
    if response.drag_started() {
        world.drag = Some(DragSession {
            payload,
            source: None,
            source_rect: response.rect,
            title: title.into(),
        });
    }
}
