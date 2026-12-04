//! Headless-тесты на настоящем egui: симуляция мыши, проверка подсветки, drop-а и вложенных панелей.

use std::rc::Rc;

use egui::{
    Align, Event, Layout as EguiLayout, Modifiers, PointerButton, Pos2, Rect, Sense, UiBuilder,
    pos2, vec2,
};
use voxy_common::str::{SharedStr, shared};
use voxy_dock::{Layout as DockLayout, *};

const CHATS: ComponentType = ComponentType("chats");
const THREAD: ComponentType = ComponentType("thread");
const PLAYER: ComponentType = ComponentType("player");
const VOICE: ComponentType = ComponentType("voice");
const USERS: ComponentType = ComponentType("users");
const BOX: ComponentType = ComponentType("box");
const PROFILE: ComponentType = ComponentType("profile");

const DOCK: SlotName = SlotName("dock");
const PARTICIPANTS: SlotName = SlotName("participants");
const INNER: SlotName = SlotName("inner");
const TINY: SlotName = SlotName("tiny");

fn r(ty: ComponentType, arg: u64) -> ComponentRef {
    ComponentRef::new(ty, arg)
}

#[derive(Default)]
struct App {
    log: Vec<String>,
    invited: Vec<u64>,
    user_rect: Option<Rect>,
}

// ---------------------------------------------------------------- поведения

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

struct ChatsB;
impl ComponentBehavior<App> for ChatsB {
    fn ty(&self) -> ComponentType {
        CHATS
    }
    fn caps(&self) -> Caps {
        Caps {
            closable: false,
            singleton: true,
            slots: &CHATS_SLOTS,
            ..Caps::default()
        }
    }
    fn title(&self, _: &Component, _: &App) -> SharedStr {
        SharedStr::from_static("Чаты")
    }
    fn ui(&self, ui: &mut egui::Ui, _c: &mut Component, cx: &mut ComponentCx<'_, '_, App>) {
        ui.label("список чатов");
        let rect = ui.available_rect_before_wrap();
        let (_, bottom) = rect.split_top_bottom_at_fraction(0.5);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(bottom)
                .layout(EguiLayout::top_down(Align::Min)),
        );
        cx.embed(&mut child, DOCK);
    }
    fn on_dock_event(
        &self,
        _c: &Component,
        ev: &DockEvent,
        state: &mut App,
        _out: &mut dyn Outbox,
    ) {
        state.log.push(format!("chats:{ev:?}"));
    }
}

struct ThreadB;
impl ComponentBehavior<App> for ThreadB {
    fn ty(&self) -> ComponentType {
        THREAD
    }
    fn caps(&self) -> Caps {
        Caps::default()
    }
    fn title(&self, c: &Component, _: &App) -> SharedStr {
        shared::format!("Чат {}", c.r#ref.arg)
    }
    fn ui(&self, ui: &mut egui::Ui, _c: &mut Component, _cx: &mut ComponentCx<'_, '_, App>) {
        ui.label("сообщения");
    }
}

struct PlayerB;
impl ComponentBehavior<App> for PlayerB {
    fn ty(&self) -> ComponentType {
        PLAYER
    }
    fn caps(&self) -> Caps {
        Caps {
            embeddable: Embeddable::OnlyIn(&[CHATS, THREAD, BOX]),
            ..Caps::default()
        }
    }
    fn title(&self, _: &Component, _: &App) -> SharedStr {
        SharedStr::from_static("Плеер")
    }
    fn ui(&self, ui: &mut egui::Ui, _c: &mut Component, _cx: &mut ComponentCx<'_, '_, App>) {
        ui.label("играет");
    }
}

struct ProfileB;
impl ComponentBehavior<App> for ProfileB {
    fn ty(&self) -> ComponentType {
        PROFILE
    }
    fn caps(&self) -> Caps {
        Caps {
            embeddable: Embeddable::Anywhere,
            ..Caps::default()
        }
    }
    fn title(&self, _: &Component, _: &App) -> SharedStr {
        SharedStr::from_static("Профиль")
    }
    fn ui(&self, ui: &mut egui::Ui, _c: &mut Component, _cx: &mut ComponentCx<'_, '_, App>) {
        ui.label("профиль");
    }
}

static VOICE_SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: PARTICIPANTS,
    kind: SlotKind::DropArea,
    accepts: AcceptRule::Payload(|p| matches!(p, DragPayload::User(_))),
    policy: DropPolicy::Notify,
    on_reject: OnReject::FallThrough,
    max_children: None,
    hint: |_| Hint::allowed("Пригласить в звонок"),
}];

struct VoiceB;
impl ComponentBehavior<App> for VoiceB {
    fn ty(&self) -> ComponentType {
        VOICE
    }
    fn caps(&self) -> Caps {
        Caps {
            singleton: true,
            slots: &VOICE_SLOTS,
            ..Caps::default()
        }
    }
    fn title(&self, _: &Component, _: &App) -> SharedStr {
        SharedStr::from_static("Звонок")
    }
    fn ui(&self, ui: &mut egui::Ui, _c: &mut Component, cx: &mut ComponentCx<'_, '_, App>) {
        let rect = ui.available_rect_before_wrap();
        ui.label("участники звонка");
        cx.drop_area(ui, PARTICIPANTS, rect);
    }
    fn on_dock_event(
        &self,
        _c: &Component,
        ev: &DockEvent,
        state: &mut App,
        _out: &mut dyn Outbox,
    ) {
        if let DockEvent::DroppedOnSlot {
            payload: DragPayload::User(id),
            ..
        } = ev
        {
            state.invited.push(*id);
        }
    }
}

struct UsersB;
impl ComponentBehavior<App> for UsersB {
    fn ty(&self) -> ComponentType {
        USERS
    }
    fn caps(&self) -> Caps {
        Caps {
            singleton: true,
            ..Caps::default()
        }
    }
    fn title(&self, _: &Component, _: &App) -> SharedStr {
        SharedStr::from_static("Пользователи")
    }
    fn ui(&self, ui: &mut egui::Ui, _c: &mut Component, cx: &mut ComponentCx<'_, '_, App>) {
        let response = ui.add(egui::Label::new("Ира").sense(Sense::drag()));
        cx.state().user_rect = Some(response.rect);
        cx.drag_source(&response, DragPayload::User(7), "Ира");
    }
}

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

struct BoxB;
impl ComponentBehavior<App> for BoxB {
    fn ty(&self) -> ComponentType {
        BOX
    }
    fn caps(&self) -> Caps {
        Caps {
            embeddable: Embeddable::Anywhere,
            slots: &BOX_SLOTS,
            ..Caps::default()
        }
    }
    fn title(&self, _: &Component, _: &App) -> SharedStr {
        SharedStr::from_static("Контейнер")
    }
    fn ui(&self, ui: &mut egui::Ui, _c: &mut Component, cx: &mut ComponentCx<'_, '_, App>) {
        let rect = ui.available_rect_before_wrap();
        let (top, bottom) = rect.split_top_bottom_at_fraction(0.5);
        let mut a = ui.new_child(
            UiBuilder::new()
                .max_rect(top)
                .layout(EguiLayout::top_down(Align::Min)),
        );
        cx.embed(&mut a, INNER);
        let mut b = ui.new_child(
            UiBuilder::new()
                .max_rect(bottom)
                .layout(EguiLayout::top_down(Align::Min)),
        );
        cx.embed(&mut b, TINY);
    }
}

// ---------------------------------------------------------------- стенд

struct Rig {
    ctx: egui::Context,
    world: DockWorld,
    reg: ComponentRegistry<App>,
    app: App,
    time: f64,
    last_events: Vec<DockEvent>,
}

impl Rig {
    fn new(layout: &DockLayout) -> Self {
        let mut reg = ComponentRegistry::default();
        reg.register(Rc::new(ChatsB));
        reg.register(Rc::new(ThreadB));
        reg.register(Rc::new(PlayerB));
        reg.register(Rc::new(ProfileB));
        reg.register(Rc::new(VoiceB));
        reg.register(Rc::new(UsersB));
        reg.register(Rc::new(BoxB));
        let mut world = DockWorld::new(DockConfig::default(), reg.caps_table());
        let report = world.apply_layout(layout);
        assert!(report.is_clean(), "{:?}", report.skipped);
        let mut rig = Self {
            ctx: egui::Context::default(),
            world,
            reg,
            app: App::default(),
            time: 0.0,
            last_events: Vec::new(),
        };
        for _ in 0..3 {
            rig.frame(vec![]);
        }
        rig
    }

    fn frame(&mut self, events: Vec<Event>) -> Vec<DockEvent> {
        self.time += 0.016;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let Rig {
            ctx,
            world,
            reg,
            app,
            ..
        } = self;
        let mut produced = Vec::new();
        let out = ctx.run_ui(input, |ui| {
            produced = world.show(ui, reg, app);
        });
        out.drop_without_applying_deltas();
        self.last_events = produced.clone();
        produced
    }

    fn moved(p: Pos2) -> Event {
        Event::PointerMoved(p)
    }

    fn button(p: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn click(&mut self, p: Pos2) {
        self.frame(vec![Self::moved(p)]);
        self.frame(vec![Self::button(p, true)]);
        self.frame(vec![Self::button(p, false)]);
        self.frame(vec![]);
    }

    fn start_drag(&mut self, from: Pos2) {
        self.frame(vec![Self::moved(from)]);
        self.frame(vec![Self::button(from, true)]);
        self.frame(vec![Self::moved(from + vec2(10.0, 0.0))]);
        self.frame(vec![Self::moved(from + vec2(24.0, 6.0))]);
    }

    fn start_drag_plain(&mut self, from: Pos2) {
        self.frame(vec![Self::moved(from)]);
        self.frame(vec![Self::button(from, true)]);
        self.frame(vec![Self::moved(from + vec2(10.0, 0.0))]);
    }

    fn hover(&mut self, to: Pos2) {
        self.frame(vec![Self::moved(to)]);
        self.frame(vec![Self::moved(to)]);
    }

    fn drop_at(&mut self, to: Pos2) -> Vec<DockEvent> {
        let events = self.frame(vec![Self::moved(to), Self::button(to, false)]);
        self.frame(vec![]);
        self.frame(vec![]);
        events
    }

    fn id(&self, c: ComponentRef) -> ComponentId {
        self.world
            .find(c)
            .unwrap_or_else(|| panic!("нет компонента {c:?}"))
    }

    fn panel(&self, c: ComponentRef) -> Rect {
        let id = self.id(c);
        self.world
            .hits()
            .iter()
            .find(|h| matches!(h.kind, HitKind::PanelEdges { near, .. } if near == id))
            .unwrap_or_else(|| panic!("нет зоны панели {c:?}"))
            .rect
    }

    fn slot(&self, host: ComponentRef, slot: SlotName) -> Rect {
        let id = self.id(host);
        self.world
            .hits()
            .iter()
            .find(
                |h| matches!(h.kind, HitKind::Slot { host: hh, slot: s } if hh == id && s == slot),
            )
            .unwrap_or_else(|| panic!("нет зоны слота {host:?}/{slot:?}"))
            .rect
    }

    fn header(&self, c: ComponentRef) -> Pos2 {
        let rect = self.panel(c);
        pos2(rect.min.x + 40.0, rect.min.y + 8.0)
    }

    fn preview(&self) -> &DropPreview {
        self.world.preview().expect("ожидалась подсветка drop-а")
    }
}

fn two_threads() -> DockLayout {
    DockLayout::hsplit(
        &[0.5],
        vec![
            DockLayout::leaf(r(THREAD, 1)),
            DockLayout::leaf(r(THREAD, 2)),
        ],
    )
}

// ---------------------------------------------------------------- split / вкладки

#[test]
fn panels_are_rendered_and_register_hit_zones() {
    let rig = Rig::new(&two_threads());
    let a = rig.panel(r(THREAD, 1));
    let b = rig.panel(r(THREAD, 2));
    assert!(a.width() > 300.0 && b.width() > 300.0);
    assert!(a.max.x <= b.min.x, "панели не пересекаются: {a:?} {b:?}");
}

#[test]
fn drag_to_the_edge_of_another_panel_splits_it() {
    let mut rig = Rig::new(&two_threads());
    let from = rig.header(r(THREAD, 2));
    rig.start_drag(from);
    assert!(rig.world.is_dragging());

    let target = rig.panel(r(THREAD, 1));
    let near_bottom = pos2(target.center().x, target.max.y - 6.0);
    rig.hover(near_bottom);
    let preview = rig.preview().clone();
    let id1 = rig.id(r(THREAD, 1));
    assert!(
        matches!(preview.intent, DropIntent::Split { near, edge: Edge::Bottom, .. } if near == id1),
        "{preview:?}"
    );
    assert!(
        preview.allowed && preview.label.is_none(),
        "обычный split без подписи"
    );
    assert!(
        preview.rect.height() < target.height(),
        "подсвечена половина панели"
    );

    rig.drop_at(near_bottom);
    assert!(!rig.world.is_dragging());
    assert_eq!(
        rig.world.snapshot(),
        DockLayout::vsplit(
            &[0.5],
            vec![
                DockLayout::leaf(r(THREAD, 1)),
                DockLayout::leaf(r(THREAD, 2))
            ]
        )
    );
}

#[test]
fn drop_on_the_center_makes_a_tab() {
    let mut rig = Rig::new(&two_threads());
    let from = rig.header(r(THREAD, 2));
    rig.start_drag(from);
    let center = rig.panel(r(THREAD, 1)).center();
    rig.hover(center);
    assert!(matches!(rig.preview().intent, DropIntent::Tab { .. }));
    rig.drop_at(center);
    assert_eq!(
        rig.world.snapshot(),
        DockLayout::tabs([r(THREAD, 1), r(THREAD, 2)]).active(1)
    );
}

#[test]
fn hovering_the_own_panel_offers_nothing_and_release_changes_nothing() {
    let mut rig = Rig::new(&two_threads());
    let before = rig.world.snapshot();
    let id2 = rig.id(r(THREAD, 2));
    let Some(panel2) = rig
        .world
        .hits()
        .iter()
        .find(|h| matches!(h.kind, HitKind::PanelEdges { near, .. } if near == id2))
        .map(|h| h.rect)
    else {
        return;
    };
    let from = pos2(panel2.min.x + 40.0, panel2.min.y + 8.0);
    rig.start_drag(from);
    rig.hover(panel2.center());
    assert!(rig.world.preview().is_none(), "на саму себя бросить нельзя");
    rig.drop_at(panel2.center());
    assert_eq!(rig.world.snapshot(), before);
    assert!(!rig.world.is_dragging());
}

#[test]
fn the_dragged_panel_is_remembered_with_its_title_for_the_card() {
    let mut rig = Rig::new(&two_threads());
    let from = rig.header(r(THREAD, 2));
    rig.start_drag(from);
    let session = rig.world.drag_session().expect("идёт перетаскивание");
    assert_eq!(session.title, "Чат 2");
    assert!(matches!(session.payload, DragPayload::Component(_)));
}

#[test]
fn escape_cancels_the_drag() {
    let mut rig = Rig::new(&two_threads());
    let before = rig.world.snapshot();
    let from = rig.header(r(THREAD, 2));
    rig.start_drag(from);
    rig.hover(rig.panel(r(THREAD, 1)).center());
    rig.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(!rig.world.is_dragging());
    rig.frame(vec![Rig::button(pos2(0.0, 0.0), false)]);
    assert_eq!(rig.world.snapshot(), before);
}

#[test]
fn tab_drag_out_of_a_stack_splits_next_to_the_remaining_tab() {
    let layout = DockLayout::hsplit(
        &[0.5],
        vec![
            DockLayout::tabs([r(THREAD, 1), r(THREAD, 2)]).active(1),
            DockLayout::leaf(r(THREAD, 3)),
        ],
    );
    let mut rig = Rig::new(&layout);
    let panel = rig.panel(r(THREAD, 2));
    // первая вкладка в таб-баре (на 28 px выше content_rect)
    rig.start_drag(pos2(panel.min.x + 30.0, panel.min.y - 14.0));
    // у правого края СВОЕЙ панели: отделяем вкладку в split
    rig.hover(pos2(panel.max.x - 8.0, panel.center().y));
    assert!(
        matches!(
            rig.preview().intent,
            DropIntent::Split {
                edge: Edge::Right,
                ..
            }
        ),
        "{:?}",
        rig.preview()
    );
    // центр своего стека — no-op
    rig.hover(panel.center());
    assert!(rig.world.preview().is_none());
}

// ---------------------------------------------------------------- клики и ресайз

#[test]
fn clicking_a_tab_activates_it() {
    let layout = DockLayout::tabs([r(THREAD, 1), r(THREAD, 2), r(THREAD, 3)]).active(2);
    let mut rig = Rig::new(&layout);
    let panel = rig.panel(r(THREAD, 3));
    rig.click(pos2(panel.min.x + 30.0, panel.min.y - 14.0));
    assert!(
        matches!(rig.world.snapshot(), DockLayout::Tabs { active: 0, .. }),
        "{:?}",
        rig.world.snapshot()
    );
}

#[test]
fn dragging_a_divider_resizes_neighbours() {
    let mut rig = Rig::new(&two_threads());
    let a = rig.panel(r(THREAD, 1));
    let divider = pos2(a.max.x + 2.5, a.center().y);
    rig.start_drag_plain(divider);
    rig.frame(vec![Rig::moved(divider + vec2(120.0, 0.0))]);
    rig.frame(vec![
        Rig::moved(divider + vec2(120.0, 0.0)),
        Rig::button(divider + vec2(120.0, 0.0), false),
    ]);
    rig.frame(vec![]);
    let DockLayout::Split { ratios, .. } = rig.world.snapshot() else {
        panic!("ожидался Split")
    };
    assert!(ratios[0] > 0.6 && ratios[0] < 0.7, "{ratios:?}");
}

// ---------------------------------------------------------------- слоты и встраивание

fn chats_and_player() -> DockLayout {
    DockLayout::hsplit(
        &[0.5],
        vec![
            DockLayout::leaf(r(CHATS, 0)),
            DockLayout::leaf(r(PLAYER, 0)),
        ],
    )
}

#[test]
fn an_empty_embed_slot_registers_its_zone_and_shows_nothing_embedded() {
    let rig = Rig::new(&chats_and_player());
    let slot = rig.slot(r(CHATS, 0), DOCK);
    let panel = rig.panel(r(CHATS, 0));
    assert!(
        panel.contains_rect(slot) && slot.height() > 100.0,
        "{slot:?} в {panel:?}"
    );
}

#[test]
fn hovering_a_slot_highlights_it_with_a_message_and_drop_embeds() {
    let mut rig = Rig::new(&chats_and_player());
    let from = rig.header(r(PLAYER, 0));
    rig.start_drag(from);
    let slot = rig.slot(r(CHATS, 0), DOCK);
    rig.hover(slot.center());

    let preview = rig.preview().clone();
    let chats = rig.id(r(CHATS, 0));
    assert_eq!(
        preview.intent,
        DropIntent::Embed {
            host: chats,
            slot: DOCK
        }
    );
    assert_eq!(
        preview.rect, slot,
        "подсвечен сам слот, а не половина панели"
    );
    assert_eq!(
        preview.label.as_ref().map(|l| l.text.as_str()),
        Some("Встроить в список чатов")
    );
    assert_eq!(preview.tone, Tone::Allowed);

    rig.drop_at(slot.center());
    assert_eq!(
        rig.world.snapshot(),
        DockLayout::leaf(r(CHATS, 0)).embed(DOCK, DockLayout::leaf(r(PLAYER, 0)))
    );
    assert!(
        rig.app.log.iter().any(|l| l.contains("Embedded")),
        "{:?}",
        rig.app.log
    );
}

#[test]
fn over_the_panel_but_outside_the_slot_it_is_a_plain_split() {
    let mut rig = Rig::new(&chats_and_player());
    let from = rig.header(r(PLAYER, 0));
    rig.start_drag(from);
    let panel = rig.panel(r(CHATS, 0));
    rig.hover(pos2(panel.min.x + 6.0, panel.min.y + 40.0));
    assert!(
        matches!(
            rig.preview().intent,
            DropIntent::Split {
                edge: Edge::Left,
                ..
            }
        ),
        "{:?}",
        rig.preview()
    );
    assert!(rig.preview().label.is_none());
}

#[test]
fn a_slot_that_rejects_falls_through_to_a_split() {
    let layout = DockLayout::hsplit(
        &[0.5],
        vec![DockLayout::leaf(r(CHATS, 0)), DockLayout::leaf(r(VOICE, 0))],
    );
    let mut rig = Rig::new(&layout);
    let from = rig.header(r(VOICE, 0));
    rig.start_drag(from);
    let slot = rig.slot(r(CHATS, 0), DOCK);
    rig.hover(slot.center());
    assert!(
        !matches!(rig.preview().intent, DropIntent::Embed { .. }),
        "{:?}",
        rig.preview()
    );
    assert!(matches!(
        rig.preview().intent,
        DropIntent::Split { .. } | DropIntent::Tab { .. }
    ));
}

#[test]
fn a_dragged_player_can_be_pulled_out_of_a_slot_to_the_edge_of_another_panel() {
    let layout = DockLayout::hsplit(
        &[0.5],
        vec![
            DockLayout::leaf(r(CHATS, 0)).embed(DOCK, DockLayout::leaf(r(PLAYER, 0))),
            DockLayout::leaf(r(THREAD, 1)),
        ],
    );
    let mut rig = Rig::new(&layout);
    let embedded = rig.panel(r(PLAYER, 0));
    let chats = rig.panel(r(CHATS, 0));
    assert!(
        chats.contains_rect(embedded),
        "плеер нарисован ВНУТРИ списка чатов"
    );

    rig.start_drag(pos2(embedded.min.x + 40.0, embedded.min.y + 8.0));
    let thread = rig.panel(r(THREAD, 1));
    let right = pos2(thread.max.x - 6.0, thread.center().y);
    rig.hover(right);
    assert!(
        matches!(
            rig.preview().intent,
            DropIntent::Split {
                edge: Edge::Right,
                ..
            }
        ),
        "{:?}",
        rig.preview()
    );

    rig.drop_at(right);
    let player = rig.id(r(PLAYER, 0));
    assert_eq!(
        rig.world.space_of(player),
        Some(rig.world.root_space()),
        "теперь панель корня"
    );
    assert_eq!(
        rig.world.snapshot(),
        DockLayout::hsplit(
            &[0.5, 0.25],
            vec![
                DockLayout::leaf(r(CHATS, 0)),
                DockLayout::leaf(r(THREAD, 1)),
                DockLayout::leaf(r(PLAYER, 0))
            ]
        )
    );
    assert!(
        rig.app.log.iter().any(|l| l.contains("Released")),
        "{:?}",
        rig.app.log
    );
}

#[test]
fn dragging_inside_an_embedded_dock_reorders_without_leaving_the_host() {
    let layout = DockLayout::leaf(r(CHATS, 0)).embed(
        DOCK,
        DockLayout::hsplit(
            &[0.5],
            vec![
                DockLayout::leaf(r(PLAYER, 0)),
                DockLayout::leaf(r(PROFILE, 1)),
            ],
        ),
    );
    let mut rig = Rig::new(&layout);
    let player = rig.panel(r(PLAYER, 0));
    let profile = rig.panel(r(PROFILE, 1));
    rig.start_drag(pos2(profile.min.x + 40.0, profile.min.y + 8.0));
    let target = pos2(player.min.x + 6.0, player.center().y);
    rig.hover(target);
    assert!(
        matches!(
            rig.preview().intent,
            DropIntent::Split {
                edge: Edge::Left,
                ..
            }
        ),
        "{:?}",
        rig.preview()
    );
    rig.drop_at(target);
    let chats = rig.id(r(CHATS, 0));
    let space = rig.world.embed_space(chats, DOCK).expect("слот создан");
    assert_eq!(
        rig.world.space_of(rig.id(r(PROFILE, 1))),
        Some(space),
        "остался внутри хозяина"
    );
}

#[test]
fn pop_out_button_moves_an_embedded_component_to_the_root() {
    let layout = DockLayout::hsplit(
        &[0.5],
        vec![
            DockLayout::leaf(r(CHATS, 0)).embed(DOCK, DockLayout::leaf(r(PLAYER, 0))),
            DockLayout::leaf(r(THREAD, 1)),
        ],
    );
    let mut rig = Rig::new(&layout);
    let embedded = rig.panel(r(PLAYER, 0));
    let pop_out = pos2(embedded.max.x - 27.0, embedded.min.y + 11.0);
    rig.click(pop_out);
    let player = rig.id(r(PLAYER, 0));
    assert_eq!(rig.world.space_of(player), Some(rig.world.root_space()));
}

// ---------------------------------------------------------------- drop-области и payload

#[test]
fn dropping_a_user_on_a_drop_area_notifies_the_host_and_moves_nothing() {
    let layout = DockLayout::hsplit(
        &[0.4],
        vec![DockLayout::leaf(r(USERS, 0)), DockLayout::leaf(r(VOICE, 0))],
    );
    let mut rig = Rig::new(&layout);
    let user = rig.app.user_rect.expect("список пользователей нарисован");
    let before = rig.world.snapshot();

    rig.start_drag(user.center());
    let session = rig.world.drag_session().expect("идёт перетаскивание");
    assert_eq!(session.payload, DragPayload::User(7));
    assert_eq!(session.source, None);

    let area = rig.slot(r(VOICE, 0), PARTICIPANTS);
    rig.hover(area.center());
    let preview = rig.preview().clone();
    assert!(matches!(preview.intent, DropIntent::Notify { .. }));
    assert_eq!(
        preview.label.as_ref().map(|l| l.text.as_str()),
        Some("Пригласить в звонок")
    );

    let events = rig.drop_at(area.center());
    let voice = rig.id(r(VOICE, 0));
    assert!(events.contains(&DockEvent::DroppedOnSlot {
        host: voice,
        slot: PARTICIPANTS,
        payload: DragPayload::User(7)
    }));
    assert!(
        rig.app.invited.contains(&7),
        "поведение хозяина среагировало: {:?}",
        rig.app.invited
    );
    assert_eq!(rig.world.snapshot(), before, "раскладка не менялась");
}

#[test]
fn a_user_cannot_be_dropped_on_plain_panels() {
    let layout = DockLayout::hsplit(
        &[0.4],
        vec![
            DockLayout::leaf(r(USERS, 0)),
            DockLayout::leaf(r(THREAD, 1)),
        ],
    );
    let mut rig = Rig::new(&layout);
    let user = rig.app.user_rect.expect("нарисован");
    rig.start_drag(user.center());
    rig.hover(rig.panel(r(THREAD, 1)).center());
    assert!(
        rig.world.preview().is_none(),
        "пользователь принимается только слотами"
    );
}

#[test]
fn a_blocking_slot_shows_a_denied_highlight_and_refuses_the_drop() {
    let layout = DockLayout::hsplit(
        &[0.5],
        vec![
            DockLayout::leaf(r(BOX, 0)).embed(TINY, DockLayout::leaf(r(PROFILE, 1))),
            DockLayout::leaf(r(PLAYER, 0)),
        ],
    );
    let mut rig = Rig::new(&layout);
    let before = rig.world.snapshot();
    rig.start_drag(rig.header(r(PLAYER, 0)));
    let inside = rig.panel(r(PROFILE, 1)).center();
    rig.hover(inside);

    let preview = rig.preview().clone();
    assert!(!preview.allowed, "{preview:?}");
    assert_eq!(preview.tone, Tone::Denied);
    assert_eq!(
        preview.label.as_ref().map(|l| l.text.as_str()),
        Some("Мало места")
    );

    rig.drop_at(inside);
    assert_eq!(
        rig.world.snapshot(),
        before,
        "заблокированный drop ничего не меняет"
    );
}

#[test]
fn deeper_zones_win_over_the_host_panel() {
    let layout = DockLayout::hsplit(
        &[0.5],
        vec![
            DockLayout::leaf(r(CHATS, 0)).embed(DOCK, DockLayout::leaf(r(PROFILE, 1))),
            DockLayout::leaf(r(PLAYER, 0)),
        ],
    );
    let mut rig = Rig::new(&layout);
    rig.start_drag(rig.header(r(PLAYER, 0)));
    let nested = rig.panel(r(PROFILE, 1));
    rig.hover(nested.center());
    let profile = rig.id(r(PROFILE, 1));
    assert!(
        matches!(
            rig.preview().intent,
            DropIntent::Tab { near, .. } | DropIntent::Split { near, .. } if near == profile
        ),
        "{:?}",
        rig.preview()
    );
    assert_eq!(
        rig.preview().label.as_ref().map(|l| l.text.as_str()),
        Some("Встроить в список чатов")
    );
}

#[test]
fn closing_the_host_through_the_ui_releases_embedded_children() {
    let layout = DockLayout::hsplit(
        &[0.5],
        vec![
            DockLayout::leaf(r(BOX, 0)).embed(INNER, DockLayout::leaf(r(PROFILE, 1))),
            DockLayout::leaf(r(THREAD, 1)),
        ],
    );
    let mut rig = Rig::new(&layout);
    let host = rig.id(r(BOX, 0));
    rig.world.defer(DockOp::Close {
        what: Target::Id(host),
    });
    rig.frame(vec![]);
    rig.frame(vec![]);
    assert!(rig.world.find(r(BOX, 0)).is_none());
    let profile = rig.id(r(PROFILE, 1));
    assert_eq!(rig.world.space_of(profile), Some(rig.world.root_space()));
}

#[test]
fn unregistered_types_render_a_placeholder_instead_of_panicking() {
    let mut rig = Rig::new(&DockLayout::leaf(r(THREAD, 1)));
    rig.reg = ComponentRegistry::default();
    for _ in 0..3 {
        rig.frame(vec![]);
    }
    assert!(!rig.world.hits().is_empty());
}
