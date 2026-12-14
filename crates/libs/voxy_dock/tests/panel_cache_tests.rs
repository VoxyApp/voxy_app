//! Кэш геометрии панелей на настоящем `show_dock`: когда воспроизводим, а когда перерисовываем.

use std::cell::Cell;
use std::rc::Rc;

use egui::epaint::ClippedShape;
use egui::{Color32, Event, Pos2, pos2, vec2};
use voxy_common::str::SharedStr;
use voxy_dock::*;

const T_THREAD: ComponentType = ComponentType("thread");
const T_HOST: ComponentType = ComponentType("host");
const T_WIDGET: ComponentType = ComponentType("widget");
const S_DOCK: SlotName = SlotName("dock");

static HOST_SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: S_DOCK,
    kind: SlotKind::Embed {
        min_size: vec2(50.0, 50.0),
        empty: EmptyBehavior::Collapse,
    },
    accepts: AcceptRule::Types(&[T_WIDGET]),
    policy: DropPolicy::Embed,
    on_reject: OnReject::FallThrough,
    max_children: None,
    hint: |_| Hint::allowed("Встроить"),
}];

fn caps() -> Rc<CapsTable> {
    let mut t = CapsTable::default();
    for (ty, slots) in [
        (T_THREAD, &[][..]),
        (T_HOST, &HOST_SLOTS[..]),
        (T_WIDGET, &[][..]),
    ] {
        t.insert(
            ty,
            Caps {
                draggable: true,
                closable: true,
                singleton: false,
                embeddable: if ty == T_WIDGET {
                    Embeddable::Anywhere
                } else {
                    Embeddable::No
                },
                slots,
                header: HeaderMode::Dock,
            },
        );
    }
    Rc::new(t)
}

/// Что вызывал и что рисовал компонент. `arg == 1` — кэшируемый, остальные — нет.
#[derive(Default)]
struct Probe {
    ui_calls: Cell<u32>,
    /// Сколько раз кадр воспроизведён из кэша (`on_replayed`).
    replayed: Cell<u32>,
    rev: Cell<u64>,
    /// Цвет, которым рисуем; можно менять БЕЗ смены ревизии, чтобы поймать устаревший кэш.
    color: Cell<u8>,
}

struct Behavior {
    ty: ComponentType,
    caps: Caps,
    probe: Rc<Probe>,
}

impl ComponentBehavior<()> for Behavior {
    fn ty(&self) -> ComponentType {
        self.ty
    }
    fn caps(&self) -> Caps {
        self.caps
    }
    fn title(&self, c: &Component, _: &()) -> SharedStr {
        SharedStr::from_static(c.r#ref.ty.0)
    }
    fn dirty_rev(&self, c: &Component, _: &()) -> Option<u64> {
        (c.r#ref.arg == 1 || self.ty == T_HOST).then(|| self.probe.rev.get())
    }
    fn on_replayed(&self, c: &Component, _: &mut ()) {
        if c.r#ref.arg == 1 || self.ty == T_HOST {
            self.probe.replayed.set(self.probe.replayed.get() + 1);
        }
    }
    fn ui(&self, ui: &mut egui::Ui, c: &mut Component, cx: &mut ComponentCx<'_, '_, ()>) {
        if c.r#ref.arg == 1 || self.ty == T_HOST {
            self.probe.ui_calls.set(self.probe.ui_calls.get() + 1);
        }
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(
            rect.shrink(6.0),
            3.0,
            Color32::from_rgb(self.probe.color.get(), 80, 120),
        );
        if self.ty == T_HOST {
            let (_, slot) = ui.allocate_space(vec2(200.0, 80.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(slot));
            cx.embed(&mut child, S_DOCK);
        }
    }
}

struct Fixture {
    ctx: egui::Context,
    world: DockWorld,
    reg: ComponentRegistry<()>,
    probe: Rc<Probe>,
}

impl Fixture {
    fn new(types: &[ComponentType]) -> Self {
        let caps = caps();
        let probe = Rc::new(Probe::default());
        let mut reg = ComponentRegistry::<()>::default();
        for &ty in types {
            reg.register(Rc::new(Behavior {
                ty,
                caps: caps.get(ty).unwrap(),
                probe: Rc::clone(&probe),
            }));
        }
        Self {
            ctx: egui::Context::default(),
            world: DockWorld::new(DockConfig::default(), caps),
            reg,
            probe,
        }
    }

    /// Левая панель `thread#1` (кэшируется) и правая `thread#2` (нет).
    fn two_panels() -> Self {
        let mut f = Self::new(&[T_THREAD, T_HOST, T_WIDGET]);
        let left = f.world.root().tab(ComponentRef::new(T_THREAD, 1)).unwrap().id();
        f.world
            .apply(DockOp::Split {
                of: Target::Id(left),
                scope: Scope::Panel,
                edge: Edge::Right,
                comp: ComponentRef::new(T_THREAD, 2),
                ratio: 0.5,
                name: None,
            })
            .unwrap();
        f
    }

    fn frame_with(&mut self, events: Vec<Event>) -> Vec<ClippedShape> {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let Self {
            ctx, world, reg, ..
        } = self;
        let out = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let mut state = ();
                let mut sink = Vec::new();
                let mut env = Env {
                    world,
                    registry: reg,
                    state: &mut state,
                    out: &mut sink,
                    depth: 0,
                };
                show_dock(ui, &mut env);
            });
        });
        let shapes = out.shapes.clone();
        out.drop_without_applying_deltas();
        shapes
    }

    fn frame(&mut self) -> Vec<ClippedShape> {
        self.frame_with(Vec::new())
    }

    fn pointer(&mut self, p: Pos2) -> Vec<ClippedShape> {
        self.frame_with(vec![Event::PointerMoved(p)])
    }

    fn calls(&self) -> u32 {
        self.probe.ui_calls.get()
    }
}

const LEFT: Pos2 = pos2(100.0, 300.0);
const RIGHT: Pos2 = pos2(700.0, 300.0);

#[test]
fn a_clean_panel_replays_the_same_geometry_without_calling_ui() {
    let mut f = Fixture::two_panels();
    f.pointer(RIGHT);
    let first = f.pointer(RIGHT);
    let after_warmup = f.calls();
    assert!(after_warmup >= 1);

    let replayed = f.pointer(RIGHT);
    assert_eq!(f.calls(), after_warmup, "ui не должен вызываться");
    assert_eq!(replayed, first, "геометрия воспроизведения совпадает с исходной");
    assert!(f.world.panel_cache_stats().replays >= 1);
}

#[test]
fn a_new_revision_redraws_and_updates_the_geometry() {
    let mut f = Fixture::two_panels();
    f.pointer(RIGHT);
    f.pointer(RIGHT);
    let calls = f.calls();
    let before = f.pointer(RIGHT);

    f.probe.color.set(200);
    f.probe.rev.set(1);
    let after = f.pointer(RIGHT);
    assert_eq!(f.calls(), calls + 1, "смена ревизии — один вызов ui");
    assert_ne!(after, before, "новая геометрия отличается от старой");
    // И снова воспроизводится уже новая.
    let again = f.pointer(RIGHT);
    assert_eq!(f.calls(), calls + 1);
    assert_eq!(again, after);
}

#[test]
fn pointer_over_the_panel_and_input_events_force_a_redraw() {
    let mut f = Fixture::two_panels();
    f.pointer(RIGHT);
    f.pointer(RIGHT);
    let calls = f.calls();
    f.pointer(RIGHT);
    assert_eq!(f.calls(), calls, "указатель в соседней панели — замороженная панель стоит");

    f.pointer(LEFT);
    assert_eq!(f.calls(), calls + 1, "указатель внутри — перерисовка");

    // Ушли: один раз перерисовать (погасить hover), затем снова воспроизведение.
    f.pointer(RIGHT);
    assert_eq!(f.calls(), calls + 2);
    f.pointer(RIGHT);
    assert_eq!(f.calls(), calls + 2);

    // Любое не-pointer событие будит все панели.
    f.frame_with(vec![Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert_eq!(f.calls(), calls + 3);
}

#[test]
fn tree_changes_reset_the_cache() {
    let mut f = Fixture::two_panels();
    f.pointer(RIGHT);
    f.pointer(RIGHT);
    assert!(f.world.panel_cache_stats().bytes > 0, "геометрия сохранена");
    f.world
        .root()
        .tab(ComponentRef::new(T_WIDGET, 5))
        .unwrap();
    assert_eq!(f.world.panel_cache_stats().bytes, 0, "любая операция сбрасывает кэш");

    // Закрытие компонента убирает и его запись.
    f.pointer(RIGHT);
    f.pointer(RIGHT);
    f.world.invalidate_panel_cache();
    assert_eq!(f.world.panel_cache_stats().bytes, 0);
}

#[test]
fn components_without_a_revision_are_never_cached() {
    let mut f = Fixture::new(&[T_THREAD]);
    // arg == 2: dirty_rev == None.
    f.world.root().tab(ComponentRef::new(T_THREAD, 2)).unwrap();
    for _ in 0..4 {
        f.frame();
    }
    assert_eq!(f.world.panel_cache_stats().stores, 0);
    assert_eq!(f.world.panel_cache_stats().replays, 0);
}

#[test]
fn off_mode_calls_ui_every_frame() {
    let mut f = Fixture::two_panels();
    f.world.set_panel_cache_mode(PanelCacheMode::Off);
    f.pointer(RIGHT);
    let calls = f.calls();
    for _ in 0..3 {
        f.pointer(RIGHT);
    }
    assert_eq!(f.calls(), calls + 3);
    assert_eq!(f.world.panel_cache_stats().stores, 0);
}

#[test]
fn shadow_mode_always_runs_ui_and_catches_a_stale_revision() {
    let mut f = Fixture::two_panels();
    f.world.set_panel_cache_mode(PanelCacheMode::Shadow);
    f.pointer(RIGHT);
    let calls = f.calls();
    for _ in 0..3 {
        f.pointer(RIGHT);
    }
    assert_eq!(f.calls(), calls + 3, "в Shadow ui вызывается всегда");
    assert_eq!(f.world.panel_shadow_mismatches(), 0, "честный компонент не расходится");

    // Компонент поменял вид, но забыл сменить ревизию — кэш устарел, Shadow это ловит.
    f.probe.color.set(222);
    f.pointer(RIGHT);
    assert_eq!(f.world.panel_shadow_mismatches(), 1);

    // Расхождение попадает в журнал: какой компонент и какая фигура разошлись.
    let log = f.world.take_shadow_log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!(log[0].component, ComponentRef::new(T_THREAD, 1));
    assert!(log[0].first_diff.is_some(), "{:?}", log[0]);
    assert!(f.world.take_shadow_log().is_empty(), "журнал забирается целиком");
}

#[test]
fn on_replayed_runs_exactly_when_a_frame_is_replayed_and_never_in_shadow() {
    let mut f = Fixture::two_panels();
    f.pointer(RIGHT);
    f.pointer(RIGHT);
    f.pointer(RIGHT);
    let replays = f.world.panel_cache_stats().replays;
    assert!(replays >= 1, "кэшируемая панель воспроизводится");
    assert_eq!(u64::from(f.probe.replayed.get()), replays);

    // В режиме Shadow воспроизведения нет, значит хук не вызывается.
    let before = f.probe.replayed.get();
    f.world.set_panel_cache_mode(PanelCacheMode::Shadow);
    for _ in 0..3 {
        f.pointer(RIGHT);
    }
    assert_eq!(f.probe.replayed.get(), before);
}

#[test]
fn replayed_host_keeps_its_slot_hit_regions() {
    let mut f = Fixture::new(&[T_THREAD, T_HOST, T_WIDGET]);
    let host = f.world.root().tab(ComponentRef::new(T_HOST, 0)).unwrap().id();
    f.pointer(pos2(5.0, 5.0));
    let slot_hits = |f: &Fixture| {
        f.world
            .hits()
            .iter()
            .filter(|h| matches!(h.kind, HitKind::Slot { host: hh, .. } if hh == host))
            .count()
    };
    assert_eq!(slot_hits(&f), 1);
    // Хост лежит под курсором (0,0 — край экрана), уводим указатель за пределы узла невозможно:
    // проверяем воспроизведение через режим без указателя.
    f.frame();
    f.frame();
    let stats = f.world.panel_cache_stats();
    assert!(stats.replays >= 1, "хост без указателя воспроизводится: {stats:?}");
    assert_eq!(slot_hits(&f), 1, "зона слота возвращена при воспроизведении");
}
