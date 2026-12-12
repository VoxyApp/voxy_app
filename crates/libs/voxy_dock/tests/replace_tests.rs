//! `DropPolicy::Replace`: полный слот не отклоняет drop, а вытесняет жильца вкладкой в root.

use egui::vec2;
use voxy_dock::*;

const HOST: ComponentType = ComponentType("host");
const CHAT: ComponentType = ComponentType("chat");
const SLOT: SlotName = SlotName("chat");

static SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: SLOT,
    kind: SlotKind::Embed {
        min_size: vec2(100.0, 100.0),
        empty: EmptyBehavior::Placeholder("Выберите чат"),
    },
    accepts: AcceptRule::Types(&[CHAT]),
    policy: DropPolicy::Replace,
    on_reject: OnReject::FallThrough,
    max_children: Some(1),
    hint: |_| Hint::allowed("Открыть чат здесь"),
}];

fn world(policy: DropPolicy) -> DockWorld {
    // Тот же слот, но с заданной политикой: для проверки, что `Embed` по-прежнему отклоняет.
    let mut table = CapsTable::default();
    let slots: &'static [SlotSpec] = if policy == DropPolicy::Replace {
        &SLOTS
    } else {
        Box::leak(Box::new([SlotSpec {
            policy,
            ..SLOTS[0]
        }]))
    };
    table.insert(
        HOST,
        Caps {
            slots,
            ..Caps::default()
        },
    );
    table.insert(
        CHAT,
        Caps {
            embeddable: Embeddable::OnlyIn(&[HOST]),
            ..Caps::default()
        },
    );
    let mut w = DockWorld::new(DockConfig::default(), std::rc::Rc::new(table));
    let report = w.apply_layout(&Layout::leaf(ComponentRef::new(HOST, 0)));
    assert!(report.is_clean(), "{:?}", report.skipped);
    w
}

fn host_id(w: &DockWorld) -> ComponentId {
    w.find(ComponentRef::new(HOST, 0)).expect("хозяин есть")
}

fn occupants(w: &DockWorld) -> Vec<u64> {
    let host = host_id(w);
    w.embed_space(host, SLOT)
        .and_then(|sp| w.tree(sp))
        .map(|t| t.components().iter().map(|c| c.r#ref.arg).collect())
        .unwrap_or_default()
}

fn embed(w: &mut DockWorld, arg: u64) -> Result<OpOutcome, DropError> {
    let host = host_id(w);
    w.apply(DockOp::Embed {
        host: Target::Id(host),
        slot: SLOT,
        comp: ComponentRef::new(CHAT, arg),
        name: None,
    })
}

fn root_args(w: &DockWorld) -> Vec<u64> {
    w.tree(w.root_space())
        .map(|t| {
            t.components()
                .iter()
                .filter(|c| c.r#ref.ty == CHAT)
                .map(|c| c.r#ref.arg)
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn embedding_into_a_full_replace_slot_evicts_the_old_chat_to_a_root_tab() {
    let mut w = world(DropPolicy::Replace);
    embed(&mut w, 1).expect("пустой слот принимает");
    embed(&mut w, 2).expect("полный слот заменяет");
    assert_eq!(occupants(&w), vec![2]);
    assert_eq!(root_args(&w), vec![1], "старый чат стал вкладкой в root");
}

#[test]
fn moving_a_tab_onto_an_occupied_replace_slot_swaps_them() {
    let mut w = world(DropPolicy::Replace);
    embed(&mut w, 1).expect("embed");
    // Чат 3 — обычная вкладка в root.
    w.apply(DockOp::Tab {
        space: w.root_space(),
        comp: ComponentRef::new(CHAT, 3),
        name: None,
    })
    .expect("вкладка");
    let id = w.find(ComponentRef::new(CHAT, 3)).expect("есть");
    let host = host_id(&w);
    w.apply(DockOp::Move {
        what: Target::Id(id),
        to: MoveTo::Slot {
            host: Target::Id(host),
            slot: SLOT,
        },
    })
    .expect("замена перетаскиванием");
    assert_eq!(occupants(&w), vec![3]);
    let mut root = root_args(&w);
    root.sort_unstable();
    assert_eq!(root, vec![1]);
}

#[test]
fn replacing_with_the_same_slot_never_exceeds_max_children() {
    let mut w = world(DropPolicy::Replace);
    for arg in 1..=5 {
        embed(&mut w, arg).expect("embed");
        assert_eq!(occupants(&w).len(), 1, "после чата {arg}");
    }
    assert_eq!(occupants(&w), vec![5]);
    assert_eq!(root_args(&w).len(), 4);
}

#[test]
fn the_plain_embed_policy_still_rejects_a_full_slot() {
    let mut w = world(DropPolicy::Embed);
    embed(&mut w, 1).expect("пустой слот принимает");
    assert_eq!(embed(&mut w, 2).err(), Some(DropError::SlotFull));
    assert_eq!(occupants(&w), vec![1]);
}
