//! Рекурсивный рендер дерева узлов — замена DockArea из egui_dock.
//!
//! Возможности:
//! - **Split** (горизонтальное/вертикальное разделение) с перетаскиваемым разделителем
//! - **Stack** (вкладки) — клик по табу переключает активную страницу
//! - **Leaf** — рендер компонента через callback `ComponentRenderer`
//! - **Embedded mode** — компонент рендерится inline без таб-бара, тонкая шапка (20px)
//!   за которую можно перетаскивать блок в другой контейнер
//! - **Drag-to-split** — перетаскивание вкладки к краю контейнера показывает ghost-подсветку
//!   и при отпускании разбивает контейнер (без кнопки ⊞)
//! - **Drag & Drop** — перетаскивание вкладки/блока на drop-zone другого узла
//!   вызывает `on_drop(dragged, target)` callback

use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, Rect, Sense, Vec2};

use super::drag::DragState;
use super::node::{Component, ComponentKind, DisplayMode};
use super::tree::DockTree;

/// Trait для рендера содержимого компонента.
/// DockArea вызывает его — не знает про AppState/MediaController.
/// Реализуется в render.rs (имеет доступ к реальным экранам).
pub trait ComponentRenderer {
    fn render_component(&mut self, ui: &mut egui::Ui, component: &mut Component);
}

/// Куда разбить при drag-to-edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropEdge {
    Left,
    Right,
    Top,
    Bottom,
    Center, // встроить как вкладку в Stack
}

impl Default for DropEdge {
    fn default() -> Self {
        DropEdge::Center
    }
}

/// Результат drop-а — что сделать с деревом.
#[derive(Clone, Debug)]
pub struct DropAction {
    pub dragged: Component,
    pub target_kind: ComponentKind,
    pub edge: DropEdge,
}

/// Callback-и для DockArea (чтобы DockArea не знал про AppState).
/// Используют `&dyn Fn` (не `&mut FnMut`) — RefCell снаружи даёт shared mutability.
pub struct DockCallbacks<'a> {
    /// Рендер содержимого компонента (реальные экраны).
    pub renderer: &'a mut dyn ComponentRenderer,
    /// Клик по табу — переключить активную вкладку (индекс в Stack).
    pub on_tab_click: &'a dyn Fn(usize),
    /// Drop перетаскиваемого компонента на целевой (dragged, target_kind, edge).
    pub on_drop: &'a dyn Fn(&Component, &Component, DropEdge),
}

/// Рендер дерева.
pub struct DockArea<'a> {
    tree: &'a mut DockTree,
    drag: &'a mut DragState,
    callbacks: DockCallbacks<'a>,
    /// Ghost-подсветка: куда бы приземлился drop (для отрисовки поверх).
    ghost: Option<(Rect, DropEdge)>,
}

impl<'a> DockArea<'a> {
    pub fn new(
        tree: &'a mut DockTree,
        drag: &'a mut DragState,
        callbacks: DockCallbacks<'a>,
    ) -> Self {
        Self {
            tree,
            drag,
            callbacks,
            ghost: None,
        }
    }

    /// Показать дерево внутри `ui`.
    pub fn show_inside(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        // Структура дерева могла измениться (drop/закрытие) — держим display в актуальном виде
        // и схлопываем Stack из одной вкладки в встроенный блок без таб-бара.
        self.tree.main.normalize_display();
        let tree = &mut self.tree;
        let drag = &mut self.drag;
        let callbacks = &mut self.callbacks;
        let ghost = &mut self.ghost;
        Self::render_tree(ui, tree, drag, callbacks, ghost, rect);

        // Рендер ghost-оверлея поверх всего (если есть)
        if let Some((ghost_rect, edge)) = ghost.take() {
            // Цвета берём из темы (как у выделения текста), а не хардкодим
            let selection = ui.visuals().selection;
            let label_color = ui.visuals().text_color();
            let painter = ui.painter();
            painter.rect_filled(ghost_rect, CornerRadius::same(4), selection.bg_fill);
            painter.rect_stroke(
                ghost_rect,
                CornerRadius::same(4),
                egui::Stroke::new(1.5, selection.stroke.color),
                egui::StrokeKind::Inside,
            );
            let edge_label = match edge {
                DropEdge::Left => "→|",
                DropEdge::Right => "|←",
                DropEdge::Top => "↓",
                DropEdge::Bottom => "↑",
                DropEdge::Center => "⊞",
            };
            painter.text(
                ghost_rect.center(),
                egui::Align2::CENTER_CENTER,
                edge_label,
                egui::FontId::proportional(14.0),
                label_color,
            );
        }

        Self::finish_drag(ui, &mut *self.drag);
    }

    /// Конец кадра: сбросить drag при отпускании/Esc, иначе нарисовать превью под курсором.
    fn finish_drag(ui: &egui::Ui, drag: &mut DragState) {
        if !drag.is_dragging() {
            return;
        }
        let (released, escape, pointer) = ui.input(|i| {
            (
                i.pointer.any_released(),
                i.key_pressed(egui::Key::Escape),
                i.pointer.latest_pos(),
            )
        });
        if released || escape {
            drag.cancel();
            return;
        }
        let (Some(pointer), Some(dragged)) = (pointer, drag.dragged.as_ref()) else {
            return;
        };

        // Размер превью — уменьшенная копия исходной панели
        let size = drag
            .source_rect
            .map(|r| r.size() * 0.5)
            .unwrap_or(Vec2::new(200.0, 120.0))
            .clamp(Vec2::new(140.0, 72.0), Vec2::new(320.0, 220.0));
        let title = dragged.label();

        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        ui.ctx().request_repaint();

        // Превью центрируется на курсоре: касание края экрана совпадает с зоной split
        egui::Area::new(egui::Id::new("voxy_dock_drag_preview"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pointer - size * 0.5)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let visuals = ui.style().visuals.clone();
                let painter = ui.painter();
                painter.rect_filled(
                    rect,
                    CornerRadius::same(6),
                    visuals.window_fill.gamma_multiply(0.9),
                );
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(6),
                    egui::Stroke::new(1.5, visuals.selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    rect.min + Vec2::new(8.0, 6.0),
                    egui::Align2::LEFT_TOP,
                    title,
                    egui::FontId::proportional(13.0),
                    visuals.text_color(),
                );
            });
    }

    fn render_tree(
        ui: &mut egui::Ui,
        tree: &mut DockTree,
        drag: &mut DragState,
        callbacks: &mut DockCallbacks,
        ghost: &mut Option<(Rect, DropEdge)>,
        rect: Rect,
    ) {
        Self::render_node(ui, &mut tree.main, drag, callbacks, ghost, rect);
    }

    fn render_node(
        ui: &mut egui::Ui,
        node: &mut super::tree::Node,
        drag: &mut DragState,
        callbacks: &mut DockCallbacks,
        ghost: &mut Option<(Rect, DropEdge)>,
        rect: Rect,
    ) {
        match node {
            super::tree::Node::Leaf { component, .. } => {
                Self::render_leaf(ui, component, drag, callbacks, ghost, rect);
            }
            super::tree::Node::Split {
                horizontal,
                children,
                ratios,
            } => {
                Self::render_split(
                    ui,
                    *horizontal,
                    children,
                    ratios,
                    drag,
                    callbacks,
                    ghost,
                    rect,
                );
            }
            super::tree::Node::Stack {
                children,
                active,
                ratio: _,
            } => {
                Self::render_stack(ui, children, active, drag, callbacks, ghost, rect);
            }
        }
    }

    /// Определить DropEdge по позиции мыши внутри rect.
    /// Зона края — доля размера панели (не фиксированные пиксели), поэтому split
    /// предлагается заранее, как только курсор уходит в сторону края. В углах
    /// выигрывает ближайший край (по нормализованному расстоянию).
    fn edge_for_pointer(rect: Rect, pointer: egui::Pos2) -> DropEdge {
        const EDGE_FRAC: f32 = 0.3;
        const MIN_ZONE: f32 = 30.0;
        let zone_x = (rect.width() * EDGE_FRAC).max(MIN_ZONE);
        let zone_y = (rect.height() * EDGE_FRAC).max(MIN_ZONE);

        // (нормализованное расстояние до края, край); < 1.0 — внутри зоны
        let candidates = [
            ((pointer.x - rect.min.x) / zone_x, DropEdge::Left),
            ((rect.max.x - pointer.x) / zone_x, DropEdge::Right),
            ((pointer.y - rect.min.y) / zone_y, DropEdge::Top),
            ((rect.max.y - pointer.y) / zone_y, DropEdge::Bottom),
        ];
        candidates
            .into_iter()
            .filter(|(d, _)| *d < 1.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(DropEdge::Center, |(_, edge)| edge)
    }

    /// Ghost-rect для данного rect + edge.
    fn ghost_rect(rect: Rect, edge: DropEdge) -> Rect {
        match edge {
            DropEdge::Left => {
                Rect::from_min_size(rect.min, Vec2::new(rect.width() * 0.5, rect.height()))
            }
            DropEdge::Right => Rect::from_min_size(
                rect.min + Vec2::new(rect.width() * 0.5, 0.0),
                Vec2::new(rect.width() * 0.5, rect.height()),
            ),
            DropEdge::Top => {
                Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height() * 0.5))
            }
            DropEdge::Bottom => Rect::from_min_size(
                rect.min + Vec2::new(0.0, rect.height() * 0.5),
                Vec2::new(rect.width(), rect.height() * 0.5),
            ),
            DropEdge::Center => rect.shrink(4.0),
        }
    }

    fn render_leaf(
        ui: &mut egui::Ui,
        component: &mut Component,
        drag: &mut DragState,
        callbacks: &mut DockCallbacks,
        ghost: &mut Option<(Rect, DropEdge)>,
        rect: Rect,
    ) {
        if !rect.is_positive() {
            return;
        }
        let is_embedded = component.display == DisplayMode::Embedded;
        let header_h = if is_embedded { 20.0 } else { 24.0 };

        let mut leaf_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        leaf_ui.set_clip_rect(rect);

        leaf_ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            leaf_ui.style().visuals.widgets.noninteractive.bg_fill,
        );

        let split_y = (rect.min.y + header_h).min(rect.max.y);
        let (header_rect, content_rect) = rect.split_top_bottom_at_y(split_y);

        // --- Шапка (drag-зона) ---
        let header_response = leaf_ui.allocate_rect(header_rect, Sense::drag());
        if header_response.drag_started() {
            drag.start(component.clone(), rect);
        }
        if header_response.hovered() && !drag.is_dragging() {
            leaf_ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        let is_dragged = drag.is_dragged(component.id);
        let text_color = leaf_ui.style().visuals.text_color();
        if is_embedded {
            // Встроенный блок: без названия вкладки — только "ручка" для перетаскивания.
            let grip = egui::Rect::from_center_size(header_rect.center(), Vec2::new(28.0, 3.0));
            leaf_ui.painter().rect_filled(
                grip,
                CornerRadius::same(2),
                text_color.gamma_multiply(if header_response.hovered() { 0.6 } else { 0.3 }),
            );
        } else {
            leaf_ui.painter().text(
                header_rect.shrink(4.0).min,
                egui::Align2::LEFT_TOP,
                component.label(),
                egui::FontId::proportional(13.0),
                text_color,
            );
        }

        // Содержимое компонента — в изолированном child Ui строго внутри content_rect
        let inner_rect = content_rect.shrink(4.0);
        if inner_rect.is_positive() {
            let mut content_ui = leaf_ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(inner_rect)
                    .layout(Layout::top_down(Align::LEFT)),
            );
            content_ui.set_clip_rect(inner_rect);
            callbacks
                .renderer
                .render_component(&mut content_ui, component);
        }

        // Перетаскиваемая панель остаётся на месте "прозрачной версией" —
        // пользователь видит, что именно и откуда он тянет.
        if is_dragged {
            leaf_ui.painter().rect_filled(
                rect,
                CornerRadius::same(4),
                leaf_ui.style().visuals.panel_fill.gamma_multiply(0.7),
            );
            leaf_ui.painter().rect_stroke(
                rect,
                CornerRadius::same(4),
                egui::Stroke::new(
                    1.0,
                    leaf_ui
                        .style()
                        .visuals
                        .selection
                        .stroke
                        .color
                        .gamma_multiply(0.5),
                ),
                egui::StrokeKind::Inside,
            );
        }

        // Drop-зона: мышь над этим листом. На саму себя drop невозможен —
        // панель сначала "становится ghost", и только потом её несут к другой.
        if drag.is_dragging() && !is_dragged {
            if let Some(pointer) = leaf_ui.input(|i| i.pointer.hover_pos()) {
                if rect.contains(pointer) {
                    let edge = Self::edge_for_pointer(rect, pointer);
                    *ghost = Some((Self::ghost_rect(rect, edge), edge));
                    if leaf_ui.input(|i| i.pointer.any_released()) {
                        if let Some(dragged) = drag.dragged.as_ref() {
                            (callbacks.on_drop)(dragged, component, edge);
                        }
                        drag.cancel();
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_split(
        ui: &mut egui::Ui,
        horizontal: bool,
        children: &mut [super::tree::Node],
        ratios: &mut Vec<f32>,
        drag: &mut DragState,
        callbacks: &mut DockCallbacks,
        ghost: &mut Option<(Rect, DropEdge)>,
        rect: Rect,
    ) {
        if children.is_empty() || !rect.is_positive() {
            return;
        }

        let mut split_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        split_ui.set_clip_rect(rect);

        let n = children.len();
        let divider_w = 4.0;
        let total = (if horizontal {
            rect.width()
        } else {
            rect.height()
        } - divider_w * (n.saturating_sub(1)) as f32)
            .max(0.0);
        let mut offset = 0.0;

        if n > 1 && ratios.len() != n - 1 {
            *ratios = vec![1.0 / n as f32; n - 1];
        }

        let child_sizes: Vec<f32> = if n > 1 && ratios.len() >= n - 1 {
            let mut sizes = Vec::with_capacity(n);
            for i in 0..n {
                let r = if i < n - 1 {
                    ratios[i]
                } else {
                    (1.0 - ratios.iter().take(n - 1).sum::<f32>()).max(0.0)
                };
                sizes.push(r * total);
            }
            sizes
        } else {
            vec![total / n as f32; n]
        };

        for (i, child) in children.iter_mut().enumerate() {
            let child_size = child_sizes[i];
            let child_rect = if horizontal {
                Rect::from_min_size(
                    rect.min + Vec2::new(offset, 0.0),
                    Vec2::new(child_size, rect.height()),
                )
            } else {
                Rect::from_min_size(
                    rect.min + Vec2::new(0.0, offset),
                    Vec2::new(rect.width(), child_size),
                )
            };

            let mut child_ui = split_ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(child_rect)
                    .layout(Layout::top_down(Align::LEFT)),
            );
            Self::render_node(&mut child_ui, child, drag, callbacks, ghost, child_rect);

            offset += child_size;

            // Разделитель
            if i < n - 1 {
                let divider_rect = if horizontal {
                    Rect::from_min_size(
                        rect.min + Vec2::new(offset, 0.0),
                        Vec2::new(divider_w, rect.height()),
                    )
                } else {
                    Rect::from_min_size(
                        rect.min + Vec2::new(0.0, offset),
                        Vec2::new(rect.width(), divider_w),
                    )
                };

                let divider_response = split_ui.allocate_rect(divider_rect, Sense::drag());
                if divider_response.hovered() || divider_response.dragged() {
                    split_ui.ctx().set_cursor_icon(if horizontal {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::ResizeVertical
                    });
                }
                if divider_response.dragged() && total > 1.0 && i < ratios.len() {
                    let delta = if horizontal {
                        divider_response.drag_delta().x
                    } else {
                        divider_response.drag_delta().y
                    };
                    let delta_ratio = delta / total;
                    let min_r = 0.1;
                    let pair_sum = if i + 1 < n - 1 {
                        ratios[i] + ratios[i + 1]
                    } else {
                        1.0 - ratios.iter().take(i).sum::<f32>()
                    };
                    let new_r =
                        (ratios[i] + delta_ratio).clamp(min_r, (pair_sum - min_r).max(min_r));
                    let actual_delta = new_r - ratios[i];
                    ratios[i] = new_r;
                    if i + 1 < n - 1 {
                        ratios[i + 1] -= actual_delta;
                    }
                    split_ui.painter().rect_filled(
                        divider_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(128, 128, 128, 96),
                    );
                } else {
                    split_ui.painter().rect_filled(
                        divider_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(64, 64, 64, 48),
                    );
                }

                offset += divider_w;
            }
        }

        // Drop-зона на пустом месте Split — цель: первый лист в Split (или root)
        if drag.is_dragging() {
            if let Some(pointer) = split_ui.input(|i| i.pointer.hover_pos()) {
                if rect.contains(pointer) && !children.iter().any(|c| c.contains_pointer(pointer)) {
                    let edge = Self::edge_for_pointer(rect, pointer);
                    *ghost = Some((Self::ghost_rect(rect, edge), edge));
                    if split_ui.input(|i| i.pointer.any_released()) {
                        if let Some(dragged) = drag.dragged.as_ref() {
                            let target = children
                                .first()
                                .and_then(|c| c.first_leaf())
                                .unwrap_or_else(|| {
                                    Component::new(ComponentKind::Container {
                                        title: "root".into(),
                                    })
                                });
                            (callbacks.on_drop)(dragged, &target, edge);
                        }
                        drag.cancel();
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_stack(
        ui: &mut egui::Ui,
        children: &mut Vec<Component>,
        active: &mut usize,
        drag: &mut DragState,
        callbacks: &mut DockCallbacks,
        ghost: &mut Option<(Rect, DropEdge)>,
        rect: Rect,
    ) {
        if children.is_empty() || !rect.is_positive() {
            return;
        }
        *active = (*active).min(children.len().saturating_sub(1));

        let mut stack_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        stack_ui.set_clip_rect(rect);

        let tab_bar_h = 28.0;
        let split_y = (rect.min.y + tab_bar_h).min(rect.max.y);
        let (tab_bar_rect, content_rect) = rect.split_top_bottom_at_y(split_y);

        // Tab bar background
        stack_ui.painter().rect_filled(
            tab_bar_rect,
            CornerRadius::ZERO,
            stack_ui.style().visuals.widgets.noninteractive.bg_fill,
        );

        // Рендер вкладок (адаптивная ширина, чтобы помещались в узких сплитах)
        let tab_w =
            ((tab_bar_rect.width() - 8.0) / children.len().max(1) as f32).clamp(60.0, 140.0);
        let mut tab_x = tab_bar_rect.min.x + 4.0;
        for (i, child) in children.iter().enumerate() {
            let label = child.label();
            let tab_rect = Rect::from_min_size(
                egui::Pos2::new(tab_x, tab_bar_rect.min.y + 2.0),
                Vec2::new(tab_w, (tab_bar_rect.height() - 4.0).max(0.0)),
            );

            let is_active = i == *active;
            let tab_response = stack_ui.allocate_rect(tab_rect, Sense::click_and_drag());

            // Клик — переключить вкладку прямо здесь (работает на любой глубине Split)
            if tab_response.clicked() {
                *active = i;
                (callbacks.on_tab_click)(i);
            }

            // Drag — начать перетаскивание ЗА ВКЛАДКУ
            if tab_response.drag_started() {
                drag.start(child.clone(), content_rect);
            }
            let tab_dragged = drag.is_dragged(child.id);

            let text_color = stack_ui.style().visuals.text_color();
            let mut bg = if is_active {
                stack_ui.style().visuals.widgets.active.bg_fill
            } else if tab_response.hovered() {
                stack_ui.style().visuals.widgets.hovered.bg_fill
            } else {
                stack_ui.style().visuals.widgets.noninteractive.bg_fill
            };
            let text_color = if tab_dragged {
                // Вкладка, которую тянут, остаётся на месте полупрозрачной
                bg = bg.gamma_multiply(0.4);
                text_color.gamma_multiply(0.4)
            } else {
                text_color
            };
            stack_ui
                .painter()
                .rect_filled(tab_rect, CornerRadius::same(4), bg);
            stack_ui
                .painter()
                .with_clip_rect(tab_rect.shrink(4.0))
                .text(
                    tab_rect.shrink(4.0).min,
                    egui::Align2::LEFT_TOP,
                    label,
                    egui::FontId::proportional(13.0),
                    text_color,
                );

            tab_x += tab_w + 2.0;
        }

        // Содержимое активной вкладки в изолированном child Ui
        if content_rect.is_positive() {
            if let Some(active_child) = children.get_mut(*active) {
                let mut content_ui = stack_ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(content_rect)
                        .layout(Layout::top_down(Align::LEFT)),
                );
                content_ui.set_clip_rect(content_rect);
                callbacks
                    .renderer
                    .render_component(&mut content_ui, active_child);
            }
        }

        // Активная вкладка тянется — её содержимое остаётся "прозрачной версией"
        if children.get(*active).is_some_and(|c| drag.is_dragged(c.id)) {
            stack_ui.painter().rect_filled(
                content_rect,
                CornerRadius::same(4),
                stack_ui.style().visuals.panel_fill.gamma_multiply(0.7),
            );
        }

        // Drop-зона над content_rect → встроить как вкладку (Center) или разбить в Split (края)
        if drag.is_dragging() {
            if let Some(pointer) = stack_ui.input(|i| i.pointer.hover_pos()) {
                if content_rect.contains(pointer) {
                    let edge = Self::edge_for_pointer(content_rect, pointer);
                    let dragged_id = drag.dragged.as_ref().map(|d| d.id);
                    let own_stack =
                        dragged_id.is_some_and(|id| children.iter().any(|c| c.id == id));

                    // Своя вкладка: центр — no-op (иначе ghost "сам в себя"),
                    // края — отделить в Split рядом с любой другой вкладкой этого стека.
                    // Чужая вкладка: целимся в активную страницу.
                    let target = if own_stack {
                        if edge == DropEdge::Center {
                            None
                        } else {
                            children.iter().find(|c| Some(c.id) != dragged_id)
                        }
                    } else {
                        children.get(*active)
                    };

                    if let Some(target) = target {
                        *ghost = Some((Self::ghost_rect(content_rect, edge), edge));
                        if stack_ui.input(|i| i.pointer.any_released()) {
                            if let Some(dragged) = drag.dragged.as_ref() {
                                (callbacks.on_drop)(dragged, target, edge);
                            }
                            drag.cancel();
                        }
                    }
                }
            }
        }
    }
}
