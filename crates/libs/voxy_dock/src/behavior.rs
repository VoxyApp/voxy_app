//! Поведения компонентов (`&self` без состояния) и контекст отрисовки `ComponentCx`.

use std::rc::Rc;

use egui::{
    Align, Align2, CornerRadius, CursorIcon, FontId, Layout, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2,
};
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
    /// Пространство, в котором лежит компонент.
    pub space: SpaceId,
    /// Вся панель компонента (шапка + тело): по ней строятся «призрак» и источник drag-а.
    pub panel_rect: Rect,
}

/// Результат [`ComponentCx::header`].
pub struct HeaderResponse {
    pub rect: Rect,
    /// Ответ ручки (весь прямоугольник шапки, под элементами компонента).
    pub handle: Response,
}

/// Помощники шапки: стандартные кнопки окна. Действия выполняются после замыкания шапки.
#[derive(Default)]
pub struct HeaderActions {
    close: bool,
    pop_out: bool,
}

const HEADER_BTN: f32 = 22.0;

impl HeaderActions {
    fn button(ui: &mut Ui, glyph: &str, tip: &str) -> bool {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(HEADER_BTN), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(4),
                ui.visuals().widgets.hovered.bg_fill,
            );
        }
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(13.0),
            ui.visuals().text_color(),
        );
        resp.on_hover_text(tip).clicked()
    }

    /// Кнопка «×». Вызывать внутри `right_to_left`-раскладки, если нужен правый край.
    pub fn close_button(&mut self, ui: &mut Ui) {
        self.close |= Self::button(ui, "×", "Закрыть");
    }

    /// Кнопка «↗» (вынести во вкладку).
    pub fn pop_out_button(&mut self, ui: &mut Ui) {
        self.pop_out |= Self::button(ui, "↗", "Вынести во вкладку");
    }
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

    /// Ручка перетаскивания всего компонента (шапка + тело). Для `Presentation::Tab` ручкой
    /// служит вкладка в таб-баре, поэтому здесь ничего не происходит.
    pub fn drag_handle(&mut self, response: &Response) {
        if self.presentation == Presentation::Tab {
            return;
        }
        let caps = self.env.world.caps_or_default(self.host.ty());
        if !caps.draggable {
            return;
        }
        if response.hovered() && !self.env.world.is_dragging() {
            response.ctx.set_cursor_icon(CursorIcon::Grab);
        }
        if response.drag_started() && self.env.world.drag.is_none() {
            let title = self.env.registry.get(self.host.ty()).map_or_else(
                || SharedStr::from(self.host.ty().0),
                |b| b.title(&self.host, &*self.env.state),
            );
            self.env.world.drag = Some(DragSession {
                payload: DragPayload::Component(self.host.id),
                source: Some(self.space),
                source_rect: self.panel_rect,
                title,
            });
        }
    }

    /// Шапка, которую рисует компонент. Под элементами лежит ручка на весь прямоугольник:
    /// кнопки и поля, добавленные в `add`, перехватывают клики, пустое место тянет компонент.
    pub fn header(
        &mut self,
        ui: &mut Ui,
        height: f32,
        add: impl FnOnce(&mut Ui, &mut HeaderActions),
    ) -> HeaderResponse {
        let avail = ui.available_rect_before_wrap();
        let rect = Rect::from_min_size(avail.min, Vec2::new(avail.width(), height.min(avail.height())));
        let handle = ui.interact(
            rect,
            ui.id().with(("dock_header", self.host.id)),
            Sense::drag(),
        );
        self.drag_handle(&handle);

        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        let mut actions = HeaderActions::default();
        add(&mut child, &mut actions);
        ui.advance_cursor_after_rect(rect);

        if actions.close {
            self.env.world.defer(DockOp::Close {
                what: Target::Id(self.host.id),
            });
        }
        if actions.pop_out {
            self.pop_out_to_root();
        }
        HeaderResponse { rect, handle }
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
