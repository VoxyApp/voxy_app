//! Тесты модели без egui: операции, политика встраивания, раскладки, перенос между пространствами.

use std::rc::Rc;

use egui::vec2;
use voxy_dock::{Layout as DockLayout, *};

pub const CHATS: ComponentType = ComponentType("chats");
pub const THREAD: ComponentType = ComponentType("thread");
pub const PLAYER: ComponentType = ComponentType("player");
pub const VOICE: ComponentType = ComponentType("voice");
pub const PROFILE: ComponentType = ComponentType("profile");
/// Универсальный хозяин для тестов вложенности: можно встроить куда угодно и в него что угодно.
pub const BOX: ComponentType = ComponentType("box");
/// Встраивается ТОЛЬКО в THREAD (у которого слотов нет): проверка `OnlyIn` в чистом виде.
pub const CLIP: ComponentType = ComponentType("clip");

pub const DOCK: SlotName = SlotName("dock");
pub const PARTICIPANTS: SlotName = SlotName("participants");
pub const INNER: SlotName = SlotName("inner");
pub const TINY: SlotName = SlotName("tiny");

fn r(ty: ComponentType, arg: u64) -> ComponentRef {
    ComponentRef::new(ty, arg)
}

static CHATS_SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: DOCK,
    kind: SlotKind::Embed {
        min_size: vec2(80.0, 40.0),
        empty: EmptyBehavior::Placeholder("Перетащите сюда плеер"),
    },
    accepts: AcceptRule::Types(&[PLAYER, PROFILE]),
    policy: DropPolicy::Embed,
    on_reject: OnReject::FallThrough,
    max_children: None,
    hint: |_| Hint::allowed("Встроить в список чатов"),
}];

static VOICE_SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: PARTICIPANTS,
    kind: SlotKind::DropArea,
    accepts: AcceptRule::Payload(|p| matches!(p, DragPayload::User(_))),
    policy: DropPolicy::Notify,
    on_reject: OnReject::FallThrough,
    max_children: None,
    hint: |_| Hint::allowed("Пригласить в звонок"),
}];

static BOX_SLOTS: [SlotSpec; 2] = [
    SlotSpec {
        name: INNER,
        kind: SlotKind::Embed {
            min_size: vec2(60.0, 30.0),
            empty: EmptyBehavior::Collapse,
        },
        accepts: AcceptRule::Any,
        policy: DropPolicy::Embed,
        on_reject: OnReject::FallThrough,
        max_children: None,
        hint: |_| Hint::allowed("Встроить"),
    },
    SlotSpec {
        name: TINY,
        kind: SlotKind::Embed {
            min_size: vec2(60.0, 30.0),
            empty: EmptyBehavior::Collapse,
        },
        accepts: AcceptRule::Any,
        policy: DropPolicy::Embed,
        on_reject: OnReject::Block("Мало места"),
        max_children: Some(1),
        hint: |_| Hint::allowed("Встроить"),
    },
];

pub fn caps_table() -> Rc<CapsTable> {
    let mut caps = CapsTable::default();
    caps.insert(
        CHATS,
        Caps {
            closable: false,
            singleton: true,
            slots: &CHATS_SLOTS,
            ..Caps::default()
        },
    );
    caps.insert(
        THREAD,
        Caps {
            singleton: true,
            ..Caps::default()
        },
    );
    caps.insert(
        PLAYER,
        Caps {
            embeddable: Embeddable::OnlyIn(&[CHATS, THREAD, BOX]),
            ..Caps::default()
        },
    );
    caps.insert(
        CLIP,
        Caps {
            embeddable: Embeddable::OnlyIn(&[THREAD]),
            ..Caps::default()
        },
    );
    caps.insert(
        VOICE,
        Caps {
            singleton: true,
            slots: &VOICE_SLOTS,
            ..Caps::default()
        },
    );
    caps.insert(
        PROFILE,
        Caps {
            singleton: true,
            embeddable: Embeddable::Anywhere,
            ..Caps::default()
        },
    );
    caps.insert(
        BOX,
        Caps {
            embeddable: Embeddable::Anywhere,
            slots: &BOX_SLOTS,
            ..Caps::default()
        },
    );
    Rc::new(caps)
}

pub fn world() -> DockWorld {
    DockWorld::new(DockConfig::default(), caps_table())
}

fn comps(world: &DockWorld, space: SpaceId) -> Vec<ComponentRef> {
    world
        .tree(space)
        .map(|t| t.components().iter().map(|c| c.r#ref).collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------- вкладки и singleton

#[test]
fn tab_builds_leaf_then_stack_and_singleton_is_idempotent() {
    let mut w = world();
    let root = w.root_space();
    w.root().tab(r(THREAD, 1)).expect("ok");
    w.root().tab(r(THREAD, 2)).expect("ok");
    assert_eq!(comps(&w, root), vec![r(THREAD, 1), r(THREAD, 2)]);

    // тот же экземпляр — не дубликат, а активация существующего
    let again = w.root().tab(r(THREAD, 1)).expect("ok").id();
    assert_eq!(Some(again), w.find(r(THREAD, 1)));
    assert_eq!(w.components().len(), 2);
    // активной стала первая вкладка
    match w.tree(root).expect("есть").root() {
        Node::Stack { active, .. } => assert_eq!(*active, 0),
        other => panic!("ожидался Stack, получили {other:?}"),
    }
}

#[test]
fn unknown_type_is_an_error_not_a_panic() {
    let mut w = world();
    let err = w.root().tab(r(ComponentType("nope"), 0)).err();
    assert_eq!(err, Some(DropError::UnknownType));
}

// ---------------------------------------------------------------- ручки-акцессоры

#[test]
fn handles_build_layouts_without_touching_nodes() {
    let mut w = world();
    let mut chats = w.root().tab(r(CHATS, 0)).expect("ok");
    chats.named(Anchor("main"));
    chats.embed(DOCK, r(PLAYER, 0)).expect("встраивается");
    let mut thread = chats.split_right(0.75, r(THREAD, 7)).expect("ok");
    thread.split_bottom(0.5, r(VOICE, 0)).expect("ok");

    let expected = DockLayout::hsplit(
        &[0.25],
        vec![
            DockLayout::leaf(r(CHATS, 0))
                .named(Anchor("main"))
                .embed(DOCK, DockLayout::leaf(r(PLAYER, 0))),
            DockLayout::vsplit(
                &[0.5],
                vec![
                    DockLayout::leaf(r(THREAD, 7)),
                    DockLayout::leaf(r(VOICE, 0)),
                ],
            ),
        ],
    );
    assert_eq!(w.snapshot(), expected);
}

#[test]
fn handle_stack_ratios_focus_and_close() {
    let mut w = world();
    let mut a = w.root().tab(r(THREAD, 1)).expect("ok");
    a.stack(r(THREAD, 2)).expect("ok");
    let mut b = a.split_right(0.5, r(THREAD, 3)).expect("ok");
    b.ratios(&[0.25]).expect("ok");
    assert_eq!(
        w.snapshot(),
        DockLayout::hsplit(
            &[0.25],
            vec![
                DockLayout::tabs([r(THREAD, 1), r(THREAD, 2)]).active(1),
                DockLayout::leaf(r(THREAD, 3)),
            ]
        )
    );
    let id = w.find(r(THREAD, 1)).expect("есть");
    w.apply(DockOp::Focus {
        what: Target::Id(id),
    })
    .expect("ok");
    assert!(matches!(
        w.snapshot(),
        DockLayout::Split { ref children, .. } if matches!(&children[0], DockLayout::Tabs { active: 0, .. })
    ));
    w.root()
        .find(r(THREAD, 3))
        .expect("есть")
        .close()
        .expect("ok");
    assert_eq!(comps(&w, w.root_space()), vec![r(THREAD, 1), r(THREAD, 2)]);
}

#[test]
fn split_group_splits_the_whole_group_not_just_the_panel() {
    let mut w = world();
    let mut a = w.root().tab(r(THREAD, 1)).expect("ok");
    a.split_bottom(0.5, r(THREAD, 2)).expect("ok");
    a.split_group(Edge::Right, 0.5, r(THREAD, 3)).expect("ok");
    assert_eq!(
        w.snapshot(),
        DockLayout::hsplit(
            &[0.5],
            vec![
                DockLayout::vsplit(
                    &[0.5],
                    vec![
                        DockLayout::leaf(r(THREAD, 1)),
                        DockLayout::leaf(r(THREAD, 2))
                    ]
                ),
                DockLayout::leaf(r(THREAD, 3)),
            ]
        )
    );
}

// ---------------------------------------------------------------- политика встраивания

#[test]
fn embeddable_rules_matrix() {
    let mut w = world();
    let mut chats = w.root().tab(r(CHATS, 0)).expect("ok");
    assert!(chats.embed(DOCK, r(PLAYER, 0)).is_ok());
    assert!(chats.embed(DOCK, r(PROFILE, 1)).is_ok());
    assert_eq!(
        chats.embed(DOCK, r(VOICE, 0)).err(),
        Some(DropError::NotAccepted)
    );
    assert_eq!(
        chats.embed(DOCK, r(THREAD, 1)).err(),
        Some(DropError::NotAccepted)
    );
    assert_eq!(
        chats.embed(DOCK, r(CHATS, 0)).err(),
        Some(DropError::NotAccepted)
    );
    assert_eq!(
        chats.embed(SlotName("nope"), r(PLAYER, 0)).err(),
        Some(DropError::UnknownSlot)
    );
    let mut voice = w.root().tab(r(VOICE, 0)).expect("ok");
    assert_eq!(
        voice.embed(PARTICIPANTS, r(PLAYER, 0)).err(),
        Some(DropError::UnknownSlot)
    );
}

#[test]
fn nothing_can_be_embedded_into_a_player() {
    let mut w = world();
    let mut player = w.root().tab(r(PLAYER, 0)).expect("ok");
    assert_eq!(
        player.embed(DOCK, r(PROFILE, 1)).err(),
        Some(DropError::UnknownSlot)
    );
}

#[test]
fn only_in_restricts_hosts() {
    let mut w = world();
    let mut boxed = w.root().tab(r(BOX, 0)).expect("ok");
    assert!(boxed.embed(INNER, r(PLAYER, 0)).is_ok());
    assert_eq!(
        boxed.embed(INNER, r(CLIP, 0)).err(),
        Some(DropError::NotAccepted)
    );
    let clip = w
        .root()
        .tab(r(CLIP, 1))
        .expect("корень ограничений не имеет")
        .id();
    let host = w.find(r(BOX, 0)).expect("есть");
    let err = w
        .apply(DockOp::Move {
            what: Target::Id(clip),
            to: MoveTo::Slot {
                host: Target::Id(host),
                slot: INNER,
            },
        })
        .err();
    assert_eq!(err, Some(DropError::NotAccepted));
}

#[test]
fn embed_in_the_same_slot_twice_is_idempotent_for_singletons_and_rejected_elsewhere() {
    let mut w = world();
    let mut chats = w.root().tab(r(CHATS, 0)).expect("ok");
    let a = chats.embed(DOCK, r(PROFILE, 1)).expect("ok").id();
    let b = chats.embed(DOCK, r(PROFILE, 1)).expect("идемпотентно").id();
    assert_eq!(a, b);
    w.root().tab(r(PROFILE, 2)).expect("ok");
    let mut chats = w.root().find(r(CHATS, 0)).expect("есть");
    assert_eq!(
        chats.embed(DOCK, r(PROFILE, 2)).err(),
        Some(DropError::Singleton)
    );
}

#[test]
fn max_children_limits_a_slot() {
    let mut w = world();
    let mut b = w.root().tab(r(BOX, 0)).expect("ok");
    assert!(b.embed(TINY, r(PROFILE, 1)).is_ok());
    assert_eq!(
        b.embed(TINY, r(PROFILE, 2)).err(),
        Some(DropError::SlotFull)
    );
}

#[test]
fn cycles_are_rejected() {
    let mut w = world();
    let a = w.root().tab(r(BOX, 1)).expect("ok").id();
    let b = w.root().tab(r(BOX, 2)).expect("ok").id();
    w.apply(DockOp::Move {
        what: Target::Id(b),
        to: MoveTo::Slot {
            host: Target::Id(a),
            slot: INNER,
        },
    })
    .expect("ok");
    for host in [b, a] {
        let err = w
            .apply(DockOp::Move {
                what: Target::Id(a),
                to: MoveTo::Slot {
                    host: Target::Id(host),
                    slot: INNER,
                },
            })
            .err();
        assert_eq!(err, Some(DropError::WouldCreateCycle), "host={host:?}");
    }
    assert_eq!(w.components().len(), 2);
}

#[test]
fn depth_limit_stops_runaway_nesting() {
    let mut w = DockWorld::new(DockConfig {
            max_embed_depth: 2,
            ..DockConfig::default()
        }, caps_table());
    let mut a = w.root().tab(r(BOX, 1)).expect("ok");
    let mut b = a.embed(INNER, r(BOX, 2)).expect("глубина 1");
    let mut c = b.embed(INNER, r(BOX, 3)).expect("глубина 2");
    assert_eq!(c.embed(INNER, r(BOX, 4)).err(), Some(DropError::DepthLimit));
}

#[test]
fn deep_nesting_works_when_the_limit_allows() {
    let mut w = DockWorld::new(DockConfig {
            max_embed_depth: 6,
            ..DockConfig::default()
        }, caps_table());
    let mut prev = w.root().tab(r(BOX, 0)).expect("ok").id();
    for level in 1..6 {
        prev = w
            .node(prev)
            .expect("есть")
            .embed(INNER, r(BOX, level))
            .expect("ok")
            .id();
    }
    assert_eq!(w.components().len(), 6);
    assert_eq!(w.depth_of(w.space_of(prev).expect("есть")), 5);
}

// ---------------------------------------------------------------- перенос и события

#[test]
fn move_between_spaces_emits_embedded_and_released() {
    let mut w = world();
    let chats = w.root().tab(r(CHATS, 0)).expect("ok").id();
    let player = w.root().tab(r(PLAYER, 0)).expect("ok").id();
    w.take_events();

    w.apply(DockOp::Move {
        what: Target::Id(player),
        to: MoveTo::Slot {
            host: Target::Id(chats),
            slot: DOCK,
        },
    })
    .expect("ok");
    let slot_space = w.embed_space(chats, DOCK).expect("создано лениво");
    assert_eq!(w.space_of(player), Some(slot_space));
    assert_eq!(
        w.take_events(),
        vec![
            DockEvent::Moved {
                id: player,
                to: slot_space
            },
            DockEvent::Embedded {
                host: chats,
                slot: DOCK,
                id: player
            },
        ]
    );

    w.apply(DockOp::Move {
        what: Target::Id(player),
        to: MoveTo::Edge {
            near: Target::Id(chats),
            edge: Edge::Right,
            ratio: 0.4,
        },
    })
    .expect("ok");
    let root = w.root_space();
    assert_eq!(w.space_of(player), Some(root));
    let events = w.take_events();
    assert!(
        events.contains(&DockEvent::Released {
            host: chats,
            slot: DOCK,
            id: player
        }),
        "{events:?}"
    );
    assert_eq!(
        w.snapshot(),
        DockLayout::hsplit(
            &[0.6],
            vec![
                DockLayout::leaf(r(CHATS, 0)),
                DockLayout::leaf(r(PLAYER, 0))
            ]
        )
    );
}

#[test]
fn move_onto_itself_or_into_a_rejecting_slot_changes_nothing() {
    let mut w = world();
    let chats = w.root().tab(r(CHATS, 0)).expect("ok").id();
    let voice = w.root().tab(r(VOICE, 0)).expect("ok").id();
    let before = w.snapshot();

    let err = w
        .apply(DockOp::Move {
            what: Target::Id(chats),
            to: MoveTo::Edge {
                near: Target::Id(chats),
                edge: Edge::Left,
                ratio: 0.5,
            },
        })
        .err();
    assert_eq!(err, Some(DropError::SelfTarget));
    let err = w
        .apply(DockOp::Move {
            what: Target::Id(voice),
            to: MoveTo::Slot {
                host: Target::Id(chats),
                slot: DOCK,
            },
        })
        .err();
    assert_eq!(err, Some(DropError::NotAccepted));
    assert_eq!(w.snapshot(), before);
}

#[test]
fn moving_inside_the_same_embedded_space_is_always_allowed() {
    let mut w = world();
    let mut chats = w.root().tab(r(CHATS, 0)).expect("ok");
    let p = chats.embed(DOCK, r(PROFILE, 1)).expect("ok").id();
    chats.embed(DOCK, r(PLAYER, 0)).expect("ok");
    let player = w.find(r(PLAYER, 0)).expect("есть");
    w.apply(DockOp::Move {
        what: Target::Id(p),
        to: MoveTo::Edge {
            near: Target::Id(player),
            edge: Edge::Right,
            ratio: 0.5,
        },
    })
    .expect("перестановка внутри слота");
}

#[test]
fn moving_into_an_embedded_panel_obeys_the_slot_rules() {
    let mut w = world();
    let mut chats = w.root().tab(r(CHATS, 0)).expect("ok");
    let player = chats.embed(DOCK, r(PLAYER, 0)).expect("ok").id();
    let voice = w.root().tab(r(VOICE, 0)).expect("ok").id();
    let err = w
        .apply(DockOp::Move {
            what: Target::Id(voice),
            to: MoveTo::Edge {
                near: Target::Id(player),
                edge: Edge::Right,
                ratio: 0.5,
            },
        })
        .err();
    assert_eq!(err, Some(DropError::NotAccepted));
}

#[test]
fn closing_a_host_releases_its_children_into_the_root() {
    let mut w = world();
    let mut b = w.root().tab(r(BOX, 0)).expect("ok");
    let inner = b.embed(INNER, r(PROFILE, 1)).expect("ok").id();
    let host = w.find(r(BOX, 0)).expect("есть");
    w.take_events();

    w.apply(DockOp::Close {
        what: Target::Id(host),
    })
    .expect("ok");
    let root = w.root_space();
    assert_eq!(w.space_of(inner), Some(root), "ребёнок вынесен в корень");
    assert!(w.embed_space(host, INNER).is_none());
    let events = w.take_events();
    assert!(events.contains(&DockEvent::Released {
        host,
        slot: INNER,
        id: inner
    }));
    assert!(events.contains(&DockEvent::Closed { id: host }));
    assert_eq!(comps(&w, root), vec![r(PROFILE, 1)]);
}

#[test]
fn nested_host_keeps_its_own_children_when_moved_between_spaces() {
    let mut w = world();
    let outer = w.root().tab(r(BOX, 1)).expect("ok").id();
    let mut other = w.root().tab(r(BOX, 2)).expect("ok");
    let leafy = other.embed(INNER, r(PROFILE, 7)).expect("ok").id();
    let other_id = other.id();
    w.apply(DockOp::Move {
        what: Target::Id(other_id),
        to: MoveTo::Slot {
            host: Target::Id(outer),
            slot: INNER,
        },
    })
    .expect("ok");
    assert_eq!(w.depth_of(w.space_of(leafy).expect("есть")), 2);
    assert!(w.is_descendant_of(leafy, outer));
}

// ---------------------------------------------------------------- drop-области (политика payload)

#[test]
fn drop_area_accepts_only_what_it_declares() {
    let mut w = world();
    let voice = w.root().tab(r(VOICE, 0)).expect("ok").id();
    let host = w.component(voice).expect("есть");
    assert!(
        w.check_slot_payload(DragPayload::User(5), None, &host, PARTICIPANTS)
            .is_ok()
    );
    assert_eq!(
        w.check_slot_payload(DragPayload::File(1), None, &host, PARTICIPANTS)
            .err(),
        Some(DropError::NotAccepted)
    );
    assert_eq!(
        w.check_slot_payload(DragPayload::User(5), None, &host, SlotName("none"))
            .err(),
        Some(DropError::UnknownSlot)
    );
}

// ---------------------------------------------------------------- раскладки

fn big_layout() -> DockLayout {
    DockLayout::hsplit(
        &[0.3, 0.25],
        vec![
            DockLayout::leaf(r(CHATS, 0)).named(Anchor("main")).embed(
                DOCK,
                DockLayout::vsplit(
                    &[0.6],
                    vec![
                        DockLayout::tabs([r(PLAYER, 1), r(PLAYER, 2)]).active(0),
                        DockLayout::leaf(r(PROFILE, 9)),
                    ],
                ),
            ),
            DockLayout::vsplit(
                &[0.7],
                vec![
                    DockLayout::tabs([r(THREAD, 1), r(THREAD, 2), r(THREAD, 3)]).active(1),
                    DockLayout::hsplit(
                        &[0.5],
                        vec![
                            DockLayout::leaf(r(VOICE, 0)),
                            DockLayout::leaf(r(BOX, 5))
                                .embed(INNER, DockLayout::leaf(r(PLAYER, 3))),
                        ],
                    ),
                ],
            ),
            DockLayout::leaf(r(BOX, 6)).embed(
                INNER,
                DockLayout::leaf(r(BOX, 7)).embed(INNER, DockLayout::leaf(r(PLAYER, 4))),
            ),
        ],
    )
}

#[test]
fn layout_roundtrips_through_the_world() {
    let mut w = world();
    let layout = big_layout();
    let report = w.apply_layout(&layout);
    assert!(report.is_clean(), "{:?}", report.skipped);
    assert_eq!(w.snapshot(), layout);
    assert_eq!(report.created.len(), 13);
}

#[test]
fn applying_the_same_layout_twice_does_not_duplicate_anything() {
    let mut w = world();
    let layout = big_layout();
    w.apply_layout(&layout);
    let first = w.snapshot();
    w.apply_layout(&layout);
    assert_eq!(w.snapshot(), first);
    assert_eq!(w.components().len(), 13);
}

#[test]
fn to_ops_replays_to_the_same_layout() {
    let layout = big_layout();
    let mut a = world();
    a.apply_layout(&layout);

    let mut b = world();
    let ops = layout.to_ops(b.root_space());
    let report = b.apply_all(&ops);
    assert!(report.is_clean(), "{:?}", report.skipped);
    assert_eq!(b.snapshot(), layout);
    assert!(ops.len() > 13, "создающие шаги + SetRatio/Focus");
}

#[test]
fn stale_layout_skips_only_what_cannot_be_applied() {
    let layout = DockLayout::hsplit(
        &[0.5],
        vec![
            DockLayout::leaf(r(CHATS, 0)),
            DockLayout::leaf(r(ComponentType("deleted_in_new_version"), 0)),
        ],
    );
    let mut w = world();
    let report = w.apply_layout(&layout);
    assert_eq!(
        report.skipped.len(),
        2,
        "сам тип и привязанный к нему SetRatio"
    );
    assert_eq!(report.skipped[0].1, DropError::UnknownType);
    assert_eq!(w.snapshot(), DockLayout::leaf(r(CHATS, 0)));
}

#[test]
fn layout_with_a_slot_that_rejects_keeps_the_rest() {
    let layout = DockLayout::leaf(r(CHATS, 0)).embed(DOCK, DockLayout::leaf(r(VOICE, 0)));
    let mut w = world();
    let report = w.apply_layout(&layout);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].1, DropError::NotAccepted);
    assert_eq!(w.snapshot(), DockLayout::leaf(r(CHATS, 0)));
}

#[test]
fn apply_layout_closes_the_previous_one_and_reports_it() {
    let mut w = world();
    w.apply_layout(&DockLayout::leaf(r(THREAD, 1)));
    w.take_events();
    w.apply_layout(&DockLayout::leaf(r(THREAD, 2)));
    let events = w.take_events();
    assert!(events.iter().any(|e| matches!(e, DockEvent::Closed { .. })));
    assert_eq!(w.snapshot(), DockLayout::leaf(r(THREAD, 2)));
}

#[test]
fn empty_world_snapshot_is_empty_and_applies_to_nothing() {
    let w = world();
    let snap = w.snapshot();
    let mut other = world();
    other.apply_layout(&DockLayout::leaf(r(THREAD, 1)));
    other.apply_layout(&snap);
    assert!(other.components().is_empty());
}

#[test]
fn anchors_resolve_in_steps_and_die_with_their_component() {
    let mut w = world();
    let mut c = w.root().tab(r(BOX, 0)).expect("ok");
    c.named(Anchor("main"));
    let id = c.id();
    w.apply(DockOp::Split {
        of: Target::Anchor(Anchor("main")),
        scope: Scope::Panel,
        edge: Edge::Right,
        comp: r(THREAD, 1),
        ratio: 0.5,
        name: Some(Anchor("right")),
    })
    .expect("ok");
    assert!(w.anchor(Anchor("right")).is_some());
    w.apply(DockOp::Close {
        what: Target::Id(id),
    })
    .expect("ok");
    assert!(w.anchor(Anchor("main")).is_none());
    assert!(w.root().anchor(Anchor("main")).is_none());
}

#[cfg(feature = "serde")]
#[test]
fn layout_and_ops_serialize_to_json_and_back() {
    let layout = big_layout();
    let json = serde_json::to_string(&layout).expect("сериализуется");
    let back: DockLayout = serde_json::from_str(&json).expect("читается");
    assert_eq!(back, layout);

    let w = world();
    let ops = layout.to_ops(w.root_space());
    let json = serde_json::to_string(&ops).expect("сериализуется");
    let back: Vec<DockOp> = serde_json::from_str(&json).expect("читается");
    assert_eq!(back, ops);

    let mut w = world();
    let from_json: DockLayout =
        serde_json::from_str(&serde_json::to_string(&layout).expect("ok")).expect("ok");
    assert!(w.apply_layout(&from_json).is_clean());
    assert_eq!(w.snapshot(), layout);
}

// ---------------------------------------------------------------- случайные последовательности

struct Rng(u64);
impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn assert_world_invariants(w: &DockWorld) {
    let all = w.components();
    let mut ids: Vec<_> = all.iter().map(|c| c.id).collect();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n, "дубликат id");

    let caps = caps_table();
    for c in &all {
        assert!(w.space_of(c.id).is_some());
        if caps.get(c.ty()).is_some_and(|k| k.singleton) {
            assert_eq!(
                all.iter().filter(|o| o.r#ref == c.r#ref).count(),
                1,
                "singleton продублирован: {:?}",
                c.r#ref
            );
        }
    }
    for sp in w.space_ids() {
        assert!(
            w.depth_of(sp) <= w.config.max_embed_depth,
            "глубина {}",
            w.depth_of(sp)
        );
        if let Some(SpaceOwner::Host { component, .. }) = w.owner(sp) {
            assert!(
                w.component(component).is_some(),
                "хозяин пропал, а пространство осталось"
            );
            for c in w.tree(sp).expect("есть").components() {
                assert!(
                    !w.is_descendant_of(component, c.id) && c.id != component,
                    "цикл"
                );
            }
        }
    }
}

#[test]
fn random_operations_keep_the_world_consistent_and_layouts_roundtrip() {
    let types = [CHATS, THREAD, PLAYER, VOICE, PROFILE, BOX];
    let slots = [DOCK, INNER, TINY, PARTICIPANTS];
    let edges = [
        Edge::Left,
        Edge::Right,
        Edge::Top,
        Edge::Bottom,
        Edge::Center,
    ];
    let mut rng = Rng(0xA076_1D64_78BD_642F);
    let mut w = DockWorld::new(DockConfig {
            max_embed_depth: 3,
            ..DockConfig::default()
        }, caps_table());
    let (mut ok, mut rejected) = (0, 0);

    for step in 0..4000 {
        let comps = w.components();
        let pick = |rng: &mut Rng| {
            comps[rng
                .next(comps.len().max(1))
                .min(comps.len().saturating_sub(1))]
            .id
        };
        let new_ref = |rng: &mut Rng| r(types[rng.next(types.len())], rng.next(4) as u64);
        let op = match (rng.next(9), comps.is_empty()) {
            (0, _) | (_, true) => DockOp::Tab {
                space: w.root_space(),
                comp: new_ref(&mut rng),
                name: None,
            },
            (1, _) => DockOp::Split {
                of: Target::Id(pick(&mut rng)),
                scope: if rng.next(2) == 0 {
                    Scope::Panel
                } else {
                    Scope::Subtree
                },
                edge: edges[rng.next(5)],
                comp: new_ref(&mut rng),
                ratio: 0.2 + 0.6 * rng.next(100) as f32 / 100.0,
                name: None,
            },
            (2, _) => DockOp::Embed {
                host: Target::Id(pick(&mut rng)),
                slot: slots[rng.next(slots.len())],
                comp: new_ref(&mut rng),
                name: None,
            },
            (3 | 4, _) => DockOp::Move {
                what: Target::Id(pick(&mut rng)),
                to: match rng.next(3) {
                    0 => MoveTo::Edge {
                        near: Target::Id(pick(&mut rng)),
                        edge: edges[rng.next(5)],
                        ratio: 0.5,
                    },
                    1 => MoveTo::Slot {
                        host: Target::Id(pick(&mut rng)),
                        slot: slots[rng.next(slots.len())],
                    },
                    _ => MoveTo::Space {
                        space: w.space_ids()[rng.next(w.space_ids().len())],
                    },
                },
            },
            (5, _) if comps.len() > 1 => DockOp::Close {
                what: Target::Id(pick(&mut rng)),
            },
            (6, _) => DockOp::Focus {
                what: Target::Id(pick(&mut rng)),
            },
            _ => DockOp::Stack {
                of: Target::Id(pick(&mut rng)),
                comp: new_ref(&mut rng),
                name: None,
            },
        };
        match w.apply(op) {
            Ok(_) => ok += 1,
            Err(_) => rejected += 1,
        }
        assert_world_invariants(&w);

        if step % 25 == 0 {
            let snap = w.snapshot();
            let mut fresh = world();
            let report = fresh.apply_layout(&snap);
            assert!(
                report.is_clean(),
                "шаг {step}: {:?}\n{snap:?}",
                report.skipped
            );
            assert_eq!(fresh.snapshot(), snap, "шаг {step}");
        }
    }
    assert!(ok > 500 && rejected > 100, "ok={ok} rejected={rejected}");
}
