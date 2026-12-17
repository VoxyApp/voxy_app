//! Отрисовка пространств (`Leaf` / `Split` / `Stack`), превью перетаскивания и завершение кадра.

use egui::{
    Align, Align2, Area, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Layout, Order,
    Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2,
};
use voxy_common::components::text::VoxyTextCache;
use voxy_common::str::SharedStr;

use crate::ComponentRegistry;
use crate::behavior::{ComponentCx, Env};
use crate::caps::{HeaderMode, Presentation, Tone};
use crate::geometry::{drag_divider, split_sizes};
use crate::ids::{Component, SpaceId};
use crate::ops::{DockOp, MoveTo, Target};
use crate::panel_cache::{
    Decision, FrameFacts, NodeFacts, NodeKey, begin_capture, finish_capture, fully_visible,
    pointer_near, read_frame_facts, replay,
};
use crate::payload::{DockEvent, DragPayload, DropIntent, DropPreview, Edge};
use crate::tree::Node;
use crate::world::{DockWorld, DragSession, HitKind, HitRegion, PanelCacheMode, SpaceOwner};

/// Отрисовать пространство целиком (корневое или вложенное).
pub fn render_space<S>(ui: &mut Ui, id: SpaceId, env: &mut Env<'_, S>) {
    let Some(mut space) = env.world.take_space(id) else {
        return;
    };
    let is_embedded_space = matches!(space.owner, SpaceOwner::Host { .. });
    let rect = ui.available_rect_before_wrap();
    render_node(ui, id, space.tree.root_mut(), is_embedded_space, env, rect);
    env.world.put_space(id, space);
}

/// Полный цикл кадра для корневого пространства:
/// `begin_frame` → отрисовка дерева и вложенных пространств → `resolve_drag` → превью → `commit` → `flush`.
pub fn show_dock<S>(ui: &mut Ui, env: &mut Env<'_, S>) {
    lib_utils::alloc_scope!("show_dock");

    env.world.begin_frame();
    let root = env.world.root_space();
    render_space(ui, root, env);

    finish_drag_frame(ui, env.world);
    env.world.flush();

    let events = env.world.take_events();

    for ev in events {
        if let Some(host_id) = event_host(&ev)
            && let Some(host_comp) = env.world.component(host_id)
            && let Some(behavior) = env.registry.get(host_comp.ty())
        {
            behavior.on_dock_event(&host_comp, &ev, env.state, env.out);
        }
        env.out.push_event(ev);
    }
}

fn event_host(ev: &DockEvent) -> Option<crate::ids::ComponentId> {
    match *ev {
        DockEvent::Embedded { host, .. }
        | DockEvent::Released { host, .. }
        | DockEvent::DroppedOnSlot { host, .. } => Some(host),
        DockEvent::Moved { .. } | DockEvent::Closed { .. } => None,
    }
}

fn render_node<S>(
    ui: &mut Ui,
    space_id: SpaceId,
    node: &mut Node,
    is_embedded_space: bool,
    env: &mut Env<'_, S>,
    rect: Rect,
) {
    match node {
        Node::Leaf(comp) => render_leaf(ui, space_id, comp, is_embedded_space, env, rect),
        Node::Split {
            horizontal,
            children,
            ratios,
        } => render_split(
            ui,
            space_id,
            *horizontal,
            children,
            ratios,
            is_embedded_space,
            env,
            rect,
        ),
        Node::Stack { children, active } => {
            render_stack(ui, space_id, children, active, is_embedded_space, env, rect)
        }
    }
}

fn is_dragged(world: &DockWorld, id: crate::ids::ComponentId) -> bool {
    world
        .drag
        .as_ref()
        .is_some_and(|d| matches!(d.payload, DragPayload::Component(did) if did == id))
}

/// Подпись внешнего вида, от которого зависит геометрия узла и чего нет в `rect`/DPI.
/// Шрифты и язык в ней не участвуют: при их смене вызывающий делает
/// [`DockWorld::invalidate_panel_cache`].
fn style_signature(ui: &Ui) -> u32 {
    use std::hash::{Hash, Hasher};
    let visuals = ui.visuals();
    let spacing = &ui.style().spacing;
    let mut h = rustc_hash::FxHasher::default();
    visuals.dark_mode.hash(&mut h);
    for color in [
        visuals.panel_fill,
        visuals.window_fill,
        visuals.extreme_bg_color,
        visuals.faint_bg_color,
        visuals.widgets.noninteractive.fg_stroke.color,
        visuals.widgets.inactive.bg_fill,
        visuals.widgets.hovered.bg_fill,
        visuals.widgets.active.bg_fill,
        visuals.selection.bg_fill,
        visuals.hyperlink_color,
    ] {
        color.to_array().hash(&mut h);
    }
    visuals
        .override_text_color
        .map(|c| c.to_array())
        .hash(&mut h);
    spacing.item_spacing.x.to_bits().hash(&mut h);
    spacing.item_spacing.y.to_bits().hash(&mut h);
    spacing.button_padding.x.to_bits().hash(&mut h);
    h.finish() as u32
}

/// Факты кадра для решения о воспроизведении; считаются один раз за проход egui.
fn frame_facts(world: &mut DockWorld, ctx: &egui::Context) -> FrameFacts {
    let pass = ctx.cumulative_pass_nr();
    if let Some((cached_pass, facts)) = world.panel_facts
        && cached_pass == pass
    {
        return facts;
    }
    let facts = read_frame_facts(ctx, world.is_dragging());
    world.panel_facts = Some((pass, facts));
    facts
}

/// Внутри `rect` есть сфокусированный виджет (мигающий курсор `TextEdit` и т.п.).
fn focus_inside(ctx: &egui::Context, rect: Rect) -> bool {
    ctx.memory(|m| m.focused())
        .and_then(|id| ctx.read_response(id))
        .is_some_and(|r| rect.intersects(r.rect))
}

/// Тело компонента: кэшированная геометрия или вызов `behavior.ui`.
fn show_content<S>(
    ui: &mut Ui,
    env: &mut Env<'_, S>,
    behavior: &dyn crate::behavior::ComponentBehavior<S>,
    component: &mut Component,
    presentation: Presentation,
    panel: Panel,
    rect: Rect,
) {
    let mode = env.world.panel_mode;
    let rev = if mode == PanelCacheMode::Off {
        None
    } else {
        behavior.dirty_rev(component, &*env.state)
    };
    let Some(rev) = rev else {
        run_behavior(ui, env, behavior, component, presentation, panel);
        return;
    };

    let ctx = ui.ctx().clone();
    let id = component.id;
    let facts = frame_facts(env.world, &ctx);
    let key = NodeKey::new(rect, ctx.pixels_per_point(), style_signature(ui), rev);
    let node = NodeFacts {
        rect,
        focus_inside: focus_inside(&ctx, rect),
        animating: false,
    };
    let decision = env.world.panel_cache.lookup(&id, Some(&key), &facts, &node);

    if decision == Decision::Replay
        && mode == PanelCacheMode::On
        && let Some((shapes, hits)) = env.world.panel_cache.replay_parts(&id)
    {
        replay(ui, &shapes);
        // Воспроизведённый узел не регистрирует зоны сам — возвращаем сохранённые.
        env.world.hits.extend(hits.iter().copied());
        behavior.on_replayed(component, &mut *env.state);
        return;
    }

    let hit_start = env.world.hits.len();
    let mark = begin_capture(ui);
    run_behavior(ui, env, behavior, component, presentation, panel);
    let mut fresh = std::mem::take(&mut env.world.capture_buf);
    finish_capture(&ctx, mark, &mut fresh);

    if decision == Decision::Replay
        && mode == PanelCacheMode::Shadow
        && let Some((saved, _)) = env.world.panel_cache.replay_parts(&id)
        && *saved != *fresh
    {
        let first_diff = saved.iter().zip(fresh.iter()).position(|(a, b)| a != b);
        let at = first_diff.unwrap_or_else(|| saved.len().min(fresh.len()));
        env.world
            .record_shadow_mismatch(crate::world::ShadowMismatch {
                component: component.r#ref,
                saved_shapes: saved.len(),
                fresh_shapes: fresh.len(),
                first_diff,
                saved_kind: saved.get(at).map_or("-", |c| shape_kind(&c.shape)),
                fresh_kind: fresh.get(at).map_or("-", |c| shape_kind(&c.shape)),
            });
    }

    // Частично невидимый узел в кэш не пишем: egui не рисует то, что вне `clip_rect`.
    if fully_visible(ui, rect) {
        let hits = env.world.hits[hit_start..].to_vec();
        env.world
            .panel_cache
            .store(id, key, fresh.clone(), hits, pointer_near(&facts, rect));
    }
    env.world.capture_buf = fresh;
}

/// Короткое имя вида фигуры для журнала расхождений.
fn shape_kind(shape: &egui::Shape) -> &'static str {
    match shape {
        egui::Shape::Noop => "noop",
        egui::Shape::Vec(_) => "vec",
        egui::Shape::Circle(_) => "circle",
        egui::Shape::LineSegment { .. } => "line",
        egui::Shape::Path(_) => "path",
        egui::Shape::Rect(_) => "rect",
        egui::Shape::Text(_) => "text",
        egui::Shape::Mesh(_) => "mesh",
        _ => "other",
    }
}

/// Где лежит панель компонента: нужна `ComponentCx` для ручки перетаскивания.
#[derive(Clone, Copy)]
struct Panel {
    space: SpaceId,
    rect: Rect,
}

/// Карточка панели: фон и тонкая обводка. Одинакова для всех панелей и вкладок.
fn paint_card(ui: &Ui, rect: Rect, radius: u8) {
    let widgets = &ui.style().visuals.widgets.noninteractive;
    let round = CornerRadius::same(radius);
    ui.painter().rect_filled(rect, round, widgets.bg_fill);
    ui.painter().rect_stroke(
        rect,
        round,
        Stroke::new(1.0, widgets.bg_stroke.color),
        StrokeKind::Inside,
    );
    // Блик по верхней кромке и тень по нижней: карточка «приподнята» над фоном.
    let r = f32::from(radius);
    ui.painter().line_segment(
        [
            rect.left_top() + Vec2::new(r, 1.5),
            rect.right_top() + Vec2::new(-r, 1.5),
        ],
        Stroke::new(1.0, Color32::from_white_alpha(20)),
    );
    ui.painter().line_segment(
        [
            rect.left_bottom() + Vec2::new(r, -1.5),
            rect.right_bottom() + Vec2::new(-r, -1.5),
        ],
        Stroke::new(1.0, Color32::from_black_alpha(70)),
    );
}

fn run_behavior<S>(
    ui: &mut Ui,
    env: &mut Env<'_, S>,
    behavior: &dyn crate::behavior::ComponentBehavior<S>,
    component: &mut Component,
    presentation: Presentation,
    panel: Panel,
) {
    let mut cx = ComponentCx {
        env,
        host: *component,
        presentation,
        space: panel.space,
        panel_rect: panel.rect,
    };
    lib_utils::alloc_scope!("dock::behavior_ui");
    behavior.ui(ui, component, &mut cx);
}

fn render_leaf<S>(
    ui: &mut Ui,
    space_id: SpaceId,
    component: &mut Component,
    is_embedded_space: bool,
    env: &mut Env<'_, S>,
    rect: Rect,
) {
    if !rect.is_positive() {
        return;
    }
    let behavior = env.registry.get(component.ty());
    let caps = env.world.caps_or_default(component.ty());
    let title = behavior.as_ref().map_or_else(
        || SharedStr::from(component.ty().0),
        |b| b.title(component, env.state),
    );
    let presentation = if is_embedded_space {
        Presentation::Embedded
    } else {
        Presentation::Leaf
    };

    let custom = caps.header == HeaderMode::Custom;
    let header_h = if custom {
        0.0
    } else if is_embedded_space {
        22.0
    } else {
        24.0
    };
    let mut leaf_ui = ui.new_child(
        UiBuilder::new()
            .id_salt(component.id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::LEFT)),
    );
    leaf_ui.set_clip_rect(rect);

    // Компонент с собственной шапкой во встроенном пространстве рисуется «вровень»: без карточки
    // и отступа — слот хозяина сам служит рамкой.
    let flush = custom && is_embedded_space;
    if !flush {
        paint_card(&leaf_ui, rect, env.world.config.style.radius);
    }

    let split_y = (rect.min.y + header_h).min(rect.max.y);
    let (header_rect, content_rect) = rect.split_top_bottom_at_y(split_y);

    let dragged = is_dragged(env.world, component.id);
    if !custom {
        let mut right_cursor = header_rect.max.x - 4.0;
        if caps.closable {
            let close_rect = Rect::from_min_size(
                pos2(right_cursor - 18.0, header_rect.min.y + 2.0),
                Vec2::splat((header_h - 4.0).max(12.0)),
            );
            right_cursor -= 20.0;
            let close_resp = leaf_ui.allocate_rect(close_rect, Sense::click());
            if close_resp.hovered() {
                leaf_ui.painter().rect_filled(
                    close_rect,
                    CornerRadius::same(3),
                    leaf_ui.style().visuals.widgets.hovered.bg_fill,
                );
            }

            paint_cached_text(
                &leaf_ui,
                leaf_ui.painter(),
                &mut env.world.close_glyph_cache,
                SharedStr::from_static("×"),
                FontId::proportional(13.0),
                leaf_ui.style().visuals.text_color(),
                close_rect.center(),
                Align2::CENTER_CENTER,
            );

            if close_resp.clicked() {
                env.world.defer(DockOp::Close {
                    what: Target::Id(component.id),
                });
            }
        }

        if is_embedded_space {
            let pop_rect = Rect::from_min_size(
                pos2(right_cursor - 18.0, header_rect.min.y + 2.0),
                Vec2::splat((header_h - 4.0).max(12.0)),
            );
            right_cursor -= 20.0;
            let pop_resp = leaf_ui
                .allocate_rect(pop_rect, Sense::click())
                .on_hover_text("Вынести во вкладку");
            if pop_resp.hovered() {
                leaf_ui.painter().rect_filled(
                    pop_rect,
                    CornerRadius::same(3),
                    leaf_ui.style().visuals.widgets.hovered.bg_fill,
                );
            }

            paint_cached_text(
                &leaf_ui,
                leaf_ui.painter(),
                &mut env.world.pop_glyph_cache,
                SharedStr::from_static("↗"),
                FontId::proportional(12.0),
                leaf_ui.style().visuals.text_color(),
                pop_rect.center(),
                Align2::CENTER_CENTER,
            );

            if pop_resp.clicked() {
                let root = env.world.root_space();
                env.world.defer(DockOp::Move {
                    what: Target::Id(component.id),
                    to: MoveTo::Space { space: root },
                });
            }
        }

        let drag_rect = Rect::from_min_max(
            header_rect.min,
            pos2(right_cursor.max(header_rect.min.x), header_rect.max.y),
        );
        let sense = if caps.draggable {
            Sense::drag()
        } else {
            Sense::hover()
        };
        let header_response = leaf_ui.allocate_rect(drag_rect, sense);
        if caps.draggable && header_response.drag_started() {
            env.world.drag = Some(DragSession {
                payload: DragPayload::Component(component.id),
                source: Some(space_id),
                source_rect: rect,
                title: title.clone(),
            });
        }
        if caps.draggable && header_response.hovered() && !env.world.is_dragging() {
            leaf_ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }

        let text_color = leaf_ui.style().visuals.text_color();
        if is_embedded_space {
            let grip = Rect::from_center_size(drag_rect.center(), Vec2::new(28.0, 3.0));
            leaf_ui.painter().rect_filled(
                grip,
                CornerRadius::same(2),
                text_color.gamma_multiply(if header_response.hovered() { 0.6 } else { 0.3 }),
            );
        } else {
            let title_cache = env
                .world
                .title_caches
                .entry(component.id)
                .or_insert_with(|| {
                    VoxyTextCache::new(title.clone(), FontId::proportional(13.0), text_color)
                });
            paint_cached_text(
                &leaf_ui,
                leaf_ui.painter(),
                title_cache,
                title,
                FontId::proportional(13.0),
                text_color,
                drag_rect.shrink(4.0).min,
                Align2::LEFT_TOP,
            );
        }
    }

    if !dragged {
        env.world.register_hit(HitRegion {
            rect,
            depth: env.depth,
            kind: HitKind::PanelEdges {
                space: space_id,
                near: component.id,
            },
        });
    }

    let inner_rect = content_rect.shrink(if flush {
        0.0
    } else if custom {
        env.world.config.style.padding
    } else {
        4.0
    });
    let panel = Panel {
        space: space_id,
        rect,
    };
    if inner_rect.is_positive() {
        let mut content_ui = leaf_ui.new_child(
            UiBuilder::new()
                .id_salt(("content", component.id))
                .max_rect(inner_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        content_ui.set_clip_rect(inner_rect);
        match behavior {
            Some(behavior) => {
                show_content(
                    &mut content_ui,
                    env,
                    behavior.as_ref(),
                    component,
                    presentation,
                    panel,
                    inner_rect,
                );
            }
            None => {
                content_ui.label(format!("Неизвестный компонент: {}", component.ty().0));
            }
        }
    }

    if dragged {
        leaf_ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            leaf_ui.style().visuals.panel_fill.gamma_multiply(0.7),
        );
        leaf_ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(
                1.0,
                leaf_ui
                    .style()
                    .visuals
                    .selection
                    .stroke
                    .color
                    .gamma_multiply(0.5),
            ),
            StrokeKind::Inside,
        );
    }
}

fn render_stack<S>(
    ui: &mut Ui,
    space_id: SpaceId,
    children: &mut Vec<Component>,
    active: &mut usize,
    is_embedded_space: bool,
    env: &mut Env<'_, S>,
    rect: Rect,
) {
    if children.is_empty() || !rect.is_positive() {
        return;
    }
    *active = (*active).min(children.len().saturating_sub(1));

    let mut stack_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::LEFT)),
    );
    stack_ui.set_clip_rect(rect);

    let tab_bar_h = 28.0;
    let split_y = (rect.min.y + tab_bar_h).min(rect.max.y);
    let (tab_bar_rect, content_rect) = rect.split_top_bottom_at_y(split_y);

    paint_card(&stack_ui, rect, env.world.config.style.radius);

    let tab_w = ((tab_bar_rect.width() - 8.0) / children.len().max(1) as f32).clamp(60.0, 150.0);
    let mut tab_x = tab_bar_rect.min.x + 4.0;

    for (i, child) in children.iter().enumerate() {
        let behavior = env.registry.get(child.ty());
        let caps = env.world.caps_or_default(child.ty());
        let label = behavior.as_ref().map_or_else(
            || SharedStr::from(child.ty().0),
            |b| b.title(child, env.state),
        );

        let tab_rect = Rect::from_min_size(
            pos2(tab_x, tab_bar_rect.min.y + 2.0),
            Vec2::new(tab_w, (tab_bar_rect.height() - 4.0).max(0.0)),
        );

        let is_active = i == *active;
        let sense = if caps.draggable {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let tab_response = stack_ui.allocate_rect(tab_rect, sense);

        if tab_response.clicked() {
            *active = i;
        }
        if caps.draggable && tab_response.drag_started() {
            env.world.drag = Some(DragSession {
                payload: DragPayload::Component(child.id),
                source: Some(space_id),
                source_rect: content_rect,
                title: label.clone(),
            });
        }

        let tab_dragged = is_dragged(env.world, child.id);
        let text_color = stack_ui.style().visuals.text_color();
        let mut bg = if is_active {
            stack_ui.style().visuals.widgets.active.bg_fill
        } else if tab_response.hovered() {
            stack_ui.style().visuals.widgets.hovered.bg_fill
        } else {
            stack_ui.style().visuals.widgets.noninteractive.bg_fill
        };
        let text_color = if tab_dragged {
            bg = bg.gamma_multiply(0.4);
            text_color.gamma_multiply(0.4)
        } else {
            text_color
        };

        stack_ui
            .painter()
            .rect_filled(tab_rect, CornerRadius::same(4), bg);

        let text_max_x = if caps.closable {
            tab_rect.max.x - 18.0
        } else {
            tab_rect.max.x - 4.0
        };
        let label_rect = Rect::from_min_max(
            tab_rect.min + Vec2::new(6.0, 4.0),
            pos2(text_max_x.max(tab_rect.min.x + 6.0), tab_rect.max.y - 2.0),
        );

        let tab_cache = env.world.title_caches.entry(child.id).or_insert_with(|| {
            VoxyTextCache::new(label.clone(), FontId::proportional(13.0), text_color)
        });
        let clipped_painter = stack_ui.painter().with_clip_rect(label_rect);
        paint_cached_text(
            &stack_ui,
            &clipped_painter,
            tab_cache,
            label,
            FontId::proportional(13.0),
            text_color,
            label_rect.min,
            Align2::LEFT_TOP,
        );

        if caps.closable {
            let close_rect = Rect::from_min_size(
                pos2(tab_rect.max.x - 16.0, tab_rect.min.y + 4.0),
                Vec2::splat(14.0),
            );
            let close_resp = stack_ui.allocate_rect(close_rect, Sense::click());
            if close_resp.hovered() {
                stack_ui.painter().rect_filled(
                    close_rect,
                    CornerRadius::same(2),
                    stack_ui.style().visuals.widgets.hovered.bg_fill,
                );
            }
            paint_cached_text(
                &stack_ui,
                stack_ui.painter(),
                &mut env.world.close_glyph_cache,
                SharedStr::from_static("×"),
                FontId::proportional(13.0),
                text_color,
                close_rect.center(),
                Align2::CENTER_CENTER,
            );
            if close_resp.clicked() {
                env.world.defer(DockOp::Close {
                    what: Target::Id(child.id),
                });
            }
        }

        tab_x += tab_w + 2.0;
    }

    if let Some(active_child) = children.get(*active)
        && content_rect.is_positive()
    {
        let dragged_is_active = is_dragged(env.world, active_child.id);
        let near_id = if dragged_is_active {
            children
                .iter()
                .find(|c| c.id != active_child.id)
                .map(|c| c.id)
        } else {
            Some(active_child.id)
        };
        if let Some(near) = near_id {
            env.world.register_hit(HitRegion {
                rect: content_rect,
                depth: env.depth,
                kind: HitKind::PanelEdges {
                    space: space_id,
                    near,
                },
            });
        }
    }

    if content_rect.is_positive()
        && let Some(active_child) = children.get_mut(*active)
    {
        let presentation = if is_embedded_space {
            Presentation::Embedded
        } else {
            Presentation::Tab
        };
        // Компонент с собственной шапкой получает внутренний отступ карточки (кроме встроенного
        // пространства, где слот хозяина сам служит рамкой).
        let custom = env.world.caps_or_default(active_child.ty()).header == HeaderMode::Custom;
        let shown_rect = if custom && !is_embedded_space {
            content_rect.shrink(env.world.config.style.padding)
        } else {
            content_rect
        };
        let mut content_ui = stack_ui.new_child(
            UiBuilder::new()
                .id_salt(("stack_content", active_child.id))
                .max_rect(shown_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        content_ui.set_clip_rect(shown_rect);
        match env.registry.get(active_child.ty()) {
            Some(behavior) => {
                show_content(
                    &mut content_ui,
                    env,
                    behavior.as_ref(),
                    active_child,
                    presentation,
                    Panel {
                        space: space_id,
                        rect: content_rect,
                    },
                    shown_rect,
                );
            }
            None => {
                content_ui.label(format!("Неизвестный компонент: {}", active_child.ty().0));
            }
        }
    }

    if children
        .get(*active)
        .is_some_and(|c| is_dragged(env.world, c.id))
    {
        stack_ui.painter().rect_filled(
            content_rect,
            CornerRadius::same(4),
            stack_ui.style().visuals.panel_fill.gamma_multiply(0.7),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_split<S>(
    ui: &mut Ui,
    space_id: SpaceId,
    horizontal: bool,
    children: &mut [Node],
    ratios: &mut Vec<f32>,
    is_embedded_space: bool,
    env: &mut Env<'_, S>,
    rect: Rect,
) {
    if children.is_empty() || !rect.is_positive() {
        return;
    }

    let mut split_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::LEFT)),
    );
    split_ui.set_clip_rect(rect);

    let n = children.len();
    let style = env.world.config.style;
    let divider_w = style.gap;
    let total = (if horizontal {
        rect.width()
    } else {
        rect.height()
    } - divider_w * (n.saturating_sub(1)) as f32)
        .max(0.0);

    if n > 1 && ratios.len() != n - 1 {
        *ratios = vec![1.0 / n as f32; n - 1];
    }

    let sizes = split_sizes(n, ratios, total);
    let mut offset = 0.0;

    for (i, child) in children.iter_mut().enumerate() {
        let child_size = sizes[i];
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

        // Соль по индексу: у «братьев» без неё одинаковый `ui.id()`, и вложенные сплиты давали
        // разделителям одинаковые ID (красная подсветка «два виджета с одним ID»).
        let mut child_ui = split_ui.new_child(
            UiBuilder::new()
                .id_salt(("split_child", space_id, i))
                .max_rect(child_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        render_node(
            &mut child_ui,
            space_id,
            child,
            is_embedded_space,
            env,
            child_rect,
        );

        offset += child_size;

        if i < n - 1 {
            offset += divider_w;
        }
    }

    // Разделители считаются вторым проходом по тем же размерам: без промежуточного вектора.
    let mut offset = 0.0;
    for (i, child_size) in sizes.iter().take(n.saturating_sub(1)).enumerate() {
        offset += child_size;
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
        offset += divider_w;
        // Зона ресайза шире видимого зазора и выходит на соседей; интерактивная зона создаётся
        // после дочерних панелей, поэтому перехватывает указатель над ними.
        let hit_rect = if horizontal {
            divider_rect.expand2(Vec2::new(
                ((style.resize_hit - divider_w) / 2.0).max(0.0),
                0.0,
            ))
        } else {
            divider_rect.expand2(Vec2::new(
                0.0,
                ((style.resize_hit - divider_w) / 2.0).max(0.0),
            ))
        };
        let response = split_ui.interact(
            hit_rect,
            split_ui.id().with(("divider", space_id, i)),
            Sense::drag(),
        );
        let active = response.hovered() || response.dragged();
        if active {
            split_ui.ctx().set_cursor_icon(if horizontal {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::ResizeVertical
            });
        }
        if response.dragged() && total > 1.0 {
            let delta = if horizontal {
                response.drag_delta().x
            } else {
                response.drag_delta().y
            };
            drag_divider(ratios, i, delta / total);
        }
        if active {
            // Короткая «риска» по центру зазора; цвет — как у выделения.
            let long = if horizontal {
                divider_rect.height()
            } else {
                divider_rect.width()
            };
            let len = (long * 0.5).min(160.0);
            let size = if horizontal {
                Vec2::new(2.0, len)
            } else {
                Vec2::new(len, 2.0)
            };
            let color = split_ui.visuals().selection.stroke.color;
            split_ui.painter().rect_filled(
                Rect::from_center_size(divider_rect.center(), size),
                CornerRadius::same(1),
                if response.dragged() {
                    color
                } else {
                    color.gamma_multiply(0.6)
                },
            );
        }
    }
}

fn finish_drag_frame(ui: &Ui, world: &mut DockWorld) {
    let Some(session) = world.drag.clone() else {
        return;
    };

    let (released, any_down, escape, pointer) = ui.input(|i| {
        (
            i.pointer.any_released(),
            i.pointer.any_down(),
            i.key_pressed(Key::Escape),
            i.pointer.latest_pos(),
        )
    });

    if escape || (!any_down && !released) {
        world.drag = None;
        world.preview = None;
        return;
    }

    let preview = pointer.and_then(|pos| world.resolve_drag(pos));
    world.preview = preview.clone();

    if released {
        if let Some(p) = preview.as_ref() {
            let _ = world.commit(p);
        }
        world.drag = None;
        world.preview = None;
        return;
    }

    if let Some(prev) = preview.as_ref() {
        paint_drop_preview(ui, prev, &mut world.preview_hint_cache);
    }

    if let Some(pointer) = pointer {
        let size = (session.source_rect.size() * 0.5)
            .clamp(Vec2::new(140.0, 64.0), Vec2::new(320.0, 220.0));

        let cursor = match preview.as_ref().map(|p| p.tone) {
            Some(Tone::Denied) => CursorIcon::NotAllowed,
            _ => CursorIcon::Grabbing,
        };
        ui.ctx().set_cursor_icon(cursor);
        ui.ctx().request_repaint();

        Area::new(Id::new("voxy_dock_drag_preview"))
            .order(Order::Tooltip)
            .fixed_pos(pointer - size * 0.5)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let visuals = &ui.style().visuals;
                let painter = ui.painter();
                painter.rect_filled(
                    rect,
                    CornerRadius::same(6),
                    visuals.window_fill.gamma_multiply(0.92),
                );
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(6),
                    Stroke::new(1.5, visuals.selection.stroke.color),
                    StrokeKind::Inside,
                );
                paint_cached_text(
                    ui,
                    painter,
                    &mut world.drag_title_cache,
                    session.title.clone(),
                    FontId::proportional(13.0),
                    visuals.text_color(),
                    rect.min + Vec2::new(8.0, 6.0),
                    Align2::LEFT_TOP,
                );
            });
    }
}

#[inline]
fn paint_cached_text(
    ui: &Ui,
    painter: &Painter,
    cache: &mut VoxyTextCache,
    text: SharedStr,
    font_id: FontId,
    color: Color32,
    pos: Pos2,
    align: Align2,
) {
    cache.set_text(text);
    cache.set_font(font_id);
    cache.set_color(color);
    let galley = cache.get_or_build_galley(ui);
    let draw_pos = align.anchor_size(pos, galley.size()).min;
    painter.galley(draw_pos, galley, Color32::PLACEHOLDER);
}

fn paint_drop_preview(ui: &Ui, preview: &DropPreview, hint_cache: &mut VoxyTextCache) {
    let visuals = ui.visuals();
    let (fill, stroke_col) = match preview.tone {
        Tone::Neutral => (
            visuals.selection.bg_fill.gamma_multiply(0.75),
            visuals.selection.stroke.color,
        ),
        Tone::Allowed => (visuals.selection.bg_fill, visuals.selection.stroke.color),
        Tone::Denied => (
            visuals.error_fg_color.gamma_multiply(0.22),
            visuals.error_fg_color,
        ),
    };

    Area::new(Id::new("voxy_dock_drop_overlay"))
        .order(Order::Foreground)
        .fixed_pos(preview.rect.min)
        .interactable(false)
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(preview.rect.size(), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, CornerRadius::same(4), fill);
            painter.rect_stroke(
                rect,
                CornerRadius::same(4),
                Stroke::new(1.5, stroke_col),
                StrokeKind::Inside,
            );

            let label = if let Some(hint) = &preview.label {
                Some(hint.text.clone())
            } else if let DropIntent::Split { edge, .. } = preview.intent {
                Some(SharedStr::from_static(match edge {
                    Edge::Left => "→|",
                    Edge::Right => "|←",
                    Edge::Top => "↓",
                    Edge::Bottom => "↑",
                    Edge::Center => "⊞",
                }))
            } else {
                None
            };

            if let Some(label) = label {
                paint_cached_text(
                    ui,
                    painter,
                    hint_cache,
                    label,
                    FontId::proportional(14.0),
                    visuals.text_color(),
                    rect.center(),
                    Align2::CENTER_CENTER,
                );
            }
        });
}

impl DockWorld {
    pub fn show<S>(
        &mut self,
        ui: &mut Ui,
        registry: &ComponentRegistry<S>,
        state: &mut S,
    ) -> Vec<DockEvent> {
        lib_utils::alloc_scope!("show_dock");
        self.begin_frame();
        let root = self.root_space();
        let mut ui_events = Vec::new();
        {
            let mut env = Env {
                world: &mut *self,
                registry,
                state: &mut *state,
                out: &mut ui_events,
                depth: 0,
            };
            render_space(ui, root, &mut env);
        }
        finish_drag_frame(ui, self);
        self.flush();

        let mut all_events = self.take_events();
        all_events.extend(ui_events);

        let mut forwarded = Vec::new();
        for event in &all_events {
            let host = match event {
                DockEvent::Embedded { host, .. }
                | DockEvent::Released { host, .. }
                | DockEvent::DroppedOnSlot { host, .. } => *host,
                _ => continue,
            };
            if let Some(comp) = self.component(host)
                && let Some(behavior) = registry.get(comp.ty())
            {
                behavior.on_dock_event(&comp, event, &mut *state, &mut forwarded);
            }
        }
        all_events.extend(forwarded);
        all_events
    }
}
