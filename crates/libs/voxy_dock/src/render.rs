//! Отрисовка пространств (`Leaf` / `Split` / `Stack`), превью перетаскивания и завершение кадра.

use egui::{
    Align, Align2, Area, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Layout, Order,
    Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2,
};
use voxy_common::components::text::VoxyTextCache;
use voxy_common::str::SharedStr;

use crate::ComponentRegistry;
use crate::behavior::{ComponentCx, Env};
use crate::caps::{Presentation, Tone};
use crate::geometry::{drag_divider, split_sizes};
use crate::ids::{Component, SpaceId};
use crate::ops::{DockOp, MoveTo, Target};
use crate::panel_cache::{
    Decision, FrameFacts, NodeFacts, NodeKey, begin_capture, finish_capture, pointer_near, replay,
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
    voxy_common::alloc_scope!("show_dock");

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
    visuals.override_text_color.map(|c| c.to_array()).hash(&mut h);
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
    let facts = ctx.input(|i| FrameFacts {
        pointer: i.pointer.latest_pos(),
        dragging: false,
        non_pointer_input: i.events.iter().any(|e| {
            !matches!(
                e,
                egui::Event::PointerMoved(_) | egui::Event::PointerGone
            )
        }) || !i.raw.dropped_files.is_empty()
            || !i.raw.hovered_files.is_empty(),
        popup_open: false,
        ..FrameFacts::default()
    });
    let facts = FrameFacts {
        dragging: world.is_dragging() || ctx.dragged_id().is_some(),
        popup_open: egui::Popup::is_any_open(ctx),
        ..facts
    };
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
    rect: Rect,
) {
    let mode = env.world.panel_mode;
    let rev = if mode == PanelCacheMode::Off {
        None
    } else {
        behavior.dirty_rev(component, &*env.state)
    };
    let Some(rev) = rev else {
        run_behavior(ui, env, behavior, component, presentation);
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
        return;
    }

    let hit_start = env.world.hits.len();
    let mark = begin_capture(ui);
    run_behavior(ui, env, behavior, component, presentation);
    let mut fresh = std::mem::take(&mut env.world.capture_buf);
    finish_capture(&ctx, mark, &mut fresh);

    if decision == Decision::Replay
        && mode == PanelCacheMode::Shadow
        && let Some((saved, _)) = env.world.panel_cache.replay_parts(&id)
        && *saved != *fresh
    {
        env.world.shadow_mismatches += 1;
    }

    let hits = env.world.hits[hit_start..].to_vec();
    env.world
        .panel_cache
        .store(id, key, fresh.clone(), hits, pointer_near(&facts, rect));
    env.world.capture_buf = fresh;
}

fn run_behavior<S>(
    ui: &mut Ui,
    env: &mut Env<'_, S>,
    behavior: &dyn crate::behavior::ComponentBehavior<S>,
    component: &mut Component,
    presentation: Presentation,
) {
    let mut cx = ComponentCx {
        env,
        host: *component,
        presentation,
    };
    voxy_common::alloc_scope!("dock::behavior_ui");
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

    let header_h = if is_embedded_space { 22.0 } else { 24.0 };
    let mut leaf_ui = ui.new_child(
        UiBuilder::new()
            .id_salt(component.id)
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

    let dragged = is_dragged(env.world, component.id);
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

    let inner_rect = content_rect.shrink(4.0);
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

    stack_ui.painter().rect_filled(
        tab_bar_rect,
        CornerRadius::ZERO,
        stack_ui.style().visuals.widgets.noninteractive.bg_fill,
    );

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
        let mut content_ui = stack_ui.new_child(
            UiBuilder::new()
                .id_salt(("stack_content", active_child.id))
                .max_rect(content_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        content_ui.set_clip_rect(content_rect);
        match env.registry.get(active_child.ty()) {
            Some(behavior) => {
                show_content(
                    &mut content_ui,
                    env,
                    behavior.as_ref(),
                    active_child,
                    presentation,
                    content_rect,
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
    let divider_w = 4.0;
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

        let mut child_ui = split_ui.new_child(
            UiBuilder::new()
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
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::ResizeVertical
                });
            }
            if divider_response.dragged() && total > 1.0 {
                let delta = if horizontal {
                    divider_response.drag_delta().x
                } else {
                    divider_response.drag_delta().y
                };
                drag_divider(ratios, i, delta / total);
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
        voxy_common::alloc_scope!("show_dock");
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
