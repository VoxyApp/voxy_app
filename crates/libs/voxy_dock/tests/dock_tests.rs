use std::rc::Rc;

use egui::{pos2, vec2};
use lib_utils::alloc::tracker::CountingAllocator;
use voxy_common::str::{SharedStr, shared};
use voxy_dock::*;

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

const T_CHATS: ComponentType = ComponentType("chats");
const T_THREAD: ComponentType = ComponentType("thread");
const T_PLAYER: ComponentType = ComponentType("player");
const T_VOICE: ComponentType = ComponentType("voice");
const T_WIDGET: ComponentType = ComponentType("widget");

const S_DOCK: SlotName = SlotName("dock");
const S_USERS: SlotName = SlotName("users");
const S_SINGLE: SlotName = SlotName("single");

static CHATS_SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: S_DOCK,
    kind: SlotKind::Embed {
        min_size: vec2(100.0, 50.0),
        empty: EmptyBehavior::Collapse,
    },
    accepts: AcceptRule::Types(&[T_PLAYER, T_WIDGET]),
    policy: DropPolicy::Embed,
    on_reject: OnReject::FallThrough,
    max_children: None,
    hint: |_| Hint::allowed("Встроить в чаты"),
}];

static PLAYER_SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: S_SINGLE,
    kind: SlotKind::Embed {
        min_size: vec2(50.0, 50.0),
        empty: EmptyBehavior::Collapse,
    },
    accepts: AcceptRule::Types(&[T_WIDGET]),
    policy: DropPolicy::Embed,
    on_reject: OnReject::Block("Слот заполнен или не подходит"),
    max_children: Some(1),
    hint: |_| Hint::allowed("Встроить виджет"),
}];

static VOICE_SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: S_USERS,
    kind: SlotKind::DropArea,
    accepts: AcceptRule::Payload(|p| matches!(p, DragPayload::User(_))),
    policy: DropPolicy::Notify,
    on_reject: OnReject::FallThrough,
    max_children: None,
    hint: |_| Hint::allowed("Пригласить в звонок"),
}];

fn test_caps() -> Rc<CapsTable> {
    let mut t = CapsTable::default();
    t.insert(
        T_CHATS,
        Caps {
            draggable: true,
            closable: false,
            singleton: true,
            embeddable: Embeddable::No,
            slots: &CHATS_SLOTS,
            header: voxy_dock::HeaderMode::Dock,
        },
    );
    t.insert(
        T_THREAD,
        Caps {
            draggable: true,
            closable: true,
            singleton: false,
            embeddable: Embeddable::No,
            slots: &[],
            header: voxy_dock::HeaderMode::Dock,
        },
    );
    t.insert(
        T_PLAYER,
        Caps {
            draggable: true,
            closable: true,
            singleton: false,
            embeddable: Embeddable::OnlyIn(&[T_CHATS, T_THREAD]),
            slots: &PLAYER_SLOTS,
            header: voxy_dock::HeaderMode::Dock,
        },
    );
    t.insert(
        T_VOICE,
        Caps {
            draggable: true,
            closable: true,
            singleton: true,
            embeddable: Embeddable::No,
            slots: &VOICE_SLOTS,
            header: voxy_dock::HeaderMode::Dock,
        },
    );
    t.insert(
        T_WIDGET,
        Caps {
            draggable: true,
            closable: true,
            singleton: false,
            embeddable: Embeddable::Anywhere,
            slots: &PLAYER_SLOTS,
            header: voxy_dock::HeaderMode::Dock,
        },
    );
    Rc::new(t)
}

#[test]
fn handles_and_layout_roundtrip_with_serde() {
    let mut world = DockWorld::new(DockConfig::default(), test_caps());

    let chats = ComponentRef::new(T_CHATS, 0);
    let player = ComponentRef::new(T_PLAYER, 0);
    let t1 = ComponentRef::new(T_THREAD, 1);
    let t2 = ComponentRef::new(T_THREAD, 2);
    let voice = ComponentRef::new(T_VOICE, 0);

    {
        let mut root = world.root();
        let mut c = root.tab(chats).unwrap();
        c.named(Anchor("main"));
        c.embed(S_DOCK, player).unwrap();
        let mut th1 = c.split_right(0.65, t1).unwrap();
        th1.stack(t2).unwrap();
        th1.split_group(Edge::Bottom, 0.4, voice).unwrap();
    }

    let snap = world.snapshot();
    let json = serde_json::to_string(&snap).unwrap();
    let restored: Layout = serde_json::from_str(&json).unwrap();
    assert_eq!(snap, restored);

    let mut world2 = DockWorld::new(DockConfig::default(), test_caps());
    let report = world2.apply_layout(&restored);
    assert!(report.is_clean(), "skipped: {:?}", report.skipped);
    assert_eq!(world2.snapshot(), snap);
}

#[test]
fn policy_enforces_matrix_cycles_depth_and_slot_capacity() {
    let mut world = DockWorld::new(
        DockConfig {
            max_embed_depth: 2,
            ..DockConfig::default()
        },
        test_caps(),
    );

    let chats_id = world
        .root()
        .tab(ComponentRef::new(T_CHATS, 0))
        .unwrap()
        .id();
    let chats = world.component(chats_id).unwrap();

    // Нельзя закрыть не-closable компонент
    assert_eq!(
        world
            .apply(DockOp::Close {
                what: Target::Id(chats_id)
            })
            .unwrap_err(),
        DropError::NotClosable
    );

    // Chats нельзя встроить в Chats
    assert_eq!(
        world
            .check_embed(chats.r#ref, Some(chats_id), &chats, S_DOCK)
            .map(|_| ()),
        Err(DropError::NotAccepted)
    );

    // Player встраивается в Chats (глубина 1)
    let player_id = world
        .apply(DockOp::Embed {
            host: Target::Id(chats_id),
            slot: S_DOCK,
            comp: ComponentRef::new(T_PLAYER, 0),
            name: None,
        })
        .unwrap()
        .created
        .unwrap();
    let player = world.component(player_id).unwrap();

    // Widget встраивается в Player (глубина 2 <= max_embed_depth)
    let w1_id = world
        .apply(DockOp::Embed {
            host: Target::Id(player_id),
            slot: S_SINGLE,
            comp: ComponentRef::new(T_WIDGET, 1),
            name: None,
        })
        .unwrap()
        .created
        .unwrap();
    let w1 = world.component(w1_id).unwrap();

    // Второй Widget в тот же слот -> SlotFull
    assert_eq!(
        world
            .check_embed(ComponentRef::new(T_WIDGET, 2), None, &player, S_SINGLE)
            .map(|_| ()),
        Err(DropError::SlotFull)
    );

    // Глубина 3 -> DepthLimit
    assert_eq!(
        world
            .check_embed(ComponentRef::new(T_WIDGET, 2), None, &w1, S_SINGLE)
            .map(|_| ()),
        Err(DropError::DepthLimit)
    );

    // Цикл: попытка встроить w1 в собственный слот
    assert_eq!(
        world
            .check_embed(w1.r#ref, Some(w1_id), &w1, S_SINGLE)
            .map(|_| ()),
        Err(DropError::WouldCreateCycle)
    );
}

#[test]
fn move_is_atomic_and_releases_children_on_close() {
    let mut world = DockWorld::new(DockConfig::default(), test_caps());
    let chats_id = world
        .root()
        .tab(ComponentRef::new(T_CHATS, 0))
        .unwrap()
        .id();
    let thread_id = world
        .apply(DockOp::Split {
            of: Target::Id(chats_id),
            scope: Scope::Panel,
            edge: Edge::Right,
            comp: ComponentRef::new(T_THREAD, 10),
            ratio: 0.5,
            name: None,
        })
        .unwrap()
        .created
        .unwrap();
    let player_id = world
        .apply(DockOp::Embed {
            host: Target::Id(chats_id),
            slot: S_DOCK,
            comp: ComponentRef::new(T_PLAYER, 0),
            name: None,
        })
        .unwrap()
        .created
        .unwrap();

    // Попытка перенести Thread в слот Chats (не принимается) не должна удалять Thread
    let err = world.apply(DockOp::Move {
        what: Target::Id(thread_id),
        to: MoveTo::Slot {
            host: Target::Id(chats_id),
            slot: S_DOCK,
        },
    });
    assert_eq!(err.unwrap_err(), DropError::NotAccepted);
    assert!(world.component(thread_id).is_some());

    // Закрытие Thread освобождает детей (если были) и удаляет компонент
    world
        .apply(DockOp::Close {
            what: Target::Id(thread_id),
        })
        .unwrap();
    assert!(world.component(thread_id).is_none());
    assert!(world.component(player_id).is_some());
}

#[test]
fn headless_egui_frame_resolves_slot_and_fallthrough() {
    struct NoopBehavior(ComponentType, Caps);
    impl ComponentBehavior<()> for NoopBehavior {
        fn ty(&self) -> ComponentType {
            self.0
        }
        fn caps(&self) -> Caps {
            self.1
        }
        fn title(&self, c: &Component, _: &()) -> SharedStr {
            if c.r#ref.arg == 0 {
                SharedStr::from_static(c.r#ref.ty.0)
            } else {
                shared::format!("{}", c.r#ref)
            }
        }
        fn ui(&self, ui: &mut egui::Ui, c: &mut Component, cx: &mut ComponentCx<'_, '_, ()>) {
            if c.ty() == T_CHATS {
                let (_, rect) = ui.allocate_space(vec2(300.0, 100.0));
                let mut child_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                cx.embed(&mut child_ui, S_DOCK);
            }
        }
    }

    let caps = test_caps();
    let mut reg = ComponentRegistry::<()>::default();
    for ty in [T_CHATS, T_THREAD, T_PLAYER, T_VOICE, T_WIDGET] {
        reg.register(Rc::new(NoopBehavior(ty, caps.get(ty).unwrap())));
    }

    let mut world = DockWorld::new(DockConfig::default(), caps);
    let chats_id = world
        .root()
        .tab(ComponentRef::new(T_CHATS, 0))
        .unwrap()
        .id();
    let player_id = world
        .root()
        .tab(ComponentRef::new(T_PLAYER, 0))
        .unwrap()
        .id();
    let thread_id = world
        .root()
        .tab(ComponentRef::new(T_THREAD, 1))
        .unwrap()
        .id();

    // Активируем вкладку Chats, чтобы в кадре отрисовался именно он и зарегистрировал свой слот
    world
        .root()
        .find(ComponentRef::new(T_CHATS, 0))
        .unwrap()
        .focus();

    let ctx = egui::Context::default();
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            pos2(0.0, 0.0),
            vec2(800.0, 600.0),
        )),
        ..Default::default()
    };

    // Прогоняем один кадр внутри CentralPanel, чтобы у ui был валидный max_rect
    let mut output = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let mut state = ();
            let mut out = Vec::new();
            let mut env = Env {
                world: &mut world,
                registry: &reg,
                state: &mut state,
                out: &mut out,
                depth: 0,
            };
            show_dock(ui, &mut env);
        });
    });
    output.textures_delta.clear();

    // Находим зарегистрированный слот Chats
    let slot_rect = world
        .hits()
        .iter()
        .find_map(|h| match h.kind {
            HitKind::Slot { host, slot } if host == chats_id && slot == S_DOCK => Some(h.rect),
            _ => None,
        })
        .expect("слот Chats должен зарегистрироваться");

    // 1) Тащим Player над слотом -> Embed
    world.start_drag(DragSession {
        payload: DragPayload::Component(player_id),
        source: Some(world.root_space()),
        source_rect: slot_rect,
        title: SharedStr::from_static("player"),
    });
    let prev = world.resolve_drag(slot_rect.center()).unwrap();
    assert_eq!(
        prev.intent,
        DropIntent::Embed {
            host: chats_id,
            slot: S_DOCK
        }
    );
    assert_eq!(prev.tone, Tone::Allowed);
    world.commit(&prev).unwrap();
    assert_eq!(
        world.space_of(player_id),
        world.embed_space(chats_id, S_DOCK)
    );

    // 2) Тащим неподходящий Thread над слотом Chats (OnReject::FallThrough) -> проваливается в Split/Tab панели
    world.start_drag(DragSession {
        payload: DragPayload::Component(thread_id),
        source: Some(world.root_space()),
        source_rect: slot_rect,
        title: SharedStr::from_static("thread"),
    });
    let fallthrough = world.resolve_drag(slot_rect.center()).unwrap();
    assert!(matches!(
        fallthrough.intent,
        DropIntent::Tab { near, .. } | DropIntent::Split { near, .. } if near == chats_id
    ));
    assert_eq!(fallthrough.tone, Tone::Neutral);
}
