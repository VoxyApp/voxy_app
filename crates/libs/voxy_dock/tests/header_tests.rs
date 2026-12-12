//! Компонент с собственной шапкой (`HeaderMode::Custom`): ручка, кнопки, режимы показа.

use std::rc::Rc;

use egui::{Event, Modifiers, PointerButton, Pos2, Rect, RichText, pos2, vec2};
use voxy_common::str::SharedStr;
use voxy_dock::{Layout as DockLayout, *};

const CARD: ComponentType = ComponentType("card");
const HOST: ComponentType = ComponentType("host");
const SLOT: SlotName = SlotName("main");

static HOST_SLOTS: [SlotSpec; 1] = [SlotSpec {
    name: SLOT,
    kind: SlotKind::Embed {
        min_size: egui::vec2(100.0, 100.0),
        empty: EmptyBehavior::Placeholder("пусто"),
    },
    accepts: AcceptRule::Types(&[CARD]),
    policy: DropPolicy::Embed,
    on_reject: OnReject::FallThrough,
    max_children: None,
    hint: |_| Hint::allowed("сюда"),
}];

/// Хозяин, у которого весь прямоугольник — слот для карточек.
struct HostB;
impl ComponentBehavior<App> for HostB {
    fn ty(&self) -> ComponentType {
        HOST
    }
    fn caps(&self) -> Caps {
        Caps {
            slots: &HOST_SLOTS,
            ..Caps::default()
        }
    }
    fn title(&self, _: &Component, _: &App) -> SharedStr {
        SharedStr::from_static("Хозяин")
    }
    fn ui(&self, ui: &mut egui::Ui, _c: &mut Component, cx: &mut ComponentCx<'_, '_, App>) {
        cx.embed(ui, SLOT);
    }
}
const HEADER_H: f32 = 24.0;

fn r(arg: u64) -> ComponentRef {
    ComponentRef::new(CARD, arg)
}

#[derive(Default)]
struct App {
    header_clicks: u32,
    body_clicks: u32,
}

struct CardB;
impl ComponentBehavior<App> for CardB {
    fn ty(&self) -> ComponentType {
        CARD
    }
    fn caps(&self) -> Caps {
        Caps {
            header: HeaderMode::Custom,
            embeddable: Embeddable::Anywhere,
            ..Caps::default()
        }
    }
    fn title(&self, _: &Component, _: &App) -> SharedStr {
        SharedStr::from_static("Карточка")
    }
    fn ui(&self, ui: &mut egui::Ui, _c: &mut Component, cx: &mut ComponentCx<'_, '_, App>) {
        let mut clicked = false;
        cx.header(ui, HEADER_H, |ui, actions| {
            // Кнопка у левого края, «×» у правого.
            clicked = ui.button(RichText::new("ok")).clicked();
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| actions.close_button(ui),
            );
        });
        if clicked {
            cx.state().header_clicks += 1;
        }
        let body = ui.available_rect_before_wrap();
        if ui.allocate_rect(body, egui::Sense::click()).clicked() {
            cx.state().body_clicks += 1;
        }
    }
}

struct Rig {
    ctx: egui::Context,
    world: DockWorld,
    reg: ComponentRegistry<App>,
    app: App,
    time: f64,
}

impl Rig {
    fn new(layout: &DockLayout) -> Self {
        let mut reg = ComponentRegistry::default();
        reg.register(Rc::new(CardB));
        reg.register(Rc::new(HostB));
        let mut world = DockWorld::new(DockConfig::default(), reg.caps_table());
        let report = world.apply_layout(layout);
        assert!(report.is_clean(), "{:?}", report.skipped);
        let mut rig = Self {
            ctx: egui::Context::default(),
            world,
            reg,
            app: App::default(),
            time: 0.0,
        };
        for _ in 0..3 {
            rig.frame(vec![]);
        }
        rig
    }

    fn frame(&mut self, events: Vec<Event>) {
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
        let out = ctx.run_ui(input, |ui| {
            world.show(ui, reg, app);
        });
        out.drop_without_applying_deltas();
    }

    fn button(p: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn press_and_move(&mut self, from: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![Self::button(from, true)]);
        self.frame(vec![Event::PointerMoved(from + vec2(10.0, 0.0))]);
        self.frame(vec![Event::PointerMoved(from + vec2(24.0, 6.0))]);
    }

    fn click(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![Self::button(p, true)]);
        self.frame(vec![Self::button(p, false)]);
        self.frame(vec![]);
    }

    fn panel(&self, c: ComponentRef) -> Rect {
        let id = self.world.find(c).expect("компонент есть");
        self.world
            .hits()
            .iter()
            .find(|h| matches!(h.kind, HitKind::PanelEdges { near, .. } if near == id))
            .expect("зона панели")
            .rect
    }

    /// Пустое место шапки: правее кнопки «ok», левее «×».
    fn empty_header(&self, c: ComponentRef) -> Pos2 {
        let p = self.panel(c);
        pos2(p.center().x, p.min.y + 8.0 + HEADER_H / 2.0)
    }
}

fn two_cards() -> DockLayout {
    DockLayout::hsplit(&[0.5], vec![DockLayout::leaf(r(1)), DockLayout::leaf(r(2))])
}

#[test]
fn custom_header_removes_the_dock_header_and_gives_the_card_the_whole_panel() {
    let rig = Rig::new(&two_cards());
    let p = rig.panel(r(1));
    // Шапка компонента начинается у верхнего края панели + внутренний отступ, а не после
    // 24-пиксельной dock-шапки.
    let handle_top = p.min.y + 8.0;
    assert!(rig.empty_header(r(1)).y < handle_top + HEADER_H);
}

#[test]
fn dragging_the_empty_header_drags_the_whole_component() {
    let mut rig = Rig::new(&two_cards());
    let panel = rig.panel(r(1));
    let id = rig.world.find(r(1)).expect("есть");
    rig.press_and_move(rig.empty_header(r(1)));
    let session = rig.world.drag_session().expect("drag начался");
    assert_eq!(session.payload, DragPayload::Component(id));
    assert_eq!(session.source_rect, panel, "тянется шапка вместе с телом");
}

#[test]
fn pressing_a_header_button_clicks_it_and_does_not_drag() {
    let mut rig = Rig::new(&two_cards());
    let p = rig.panel(r(1));
    let on_button = pos2(p.min.x + 8.0 + 14.0, p.min.y + 8.0 + HEADER_H / 2.0);
    rig.click(on_button);
    assert_eq!(rig.app.header_clicks, 1);
    assert!(!rig.world.is_dragging());
}

#[test]
fn dragging_the_body_does_not_start_a_drag() {
    let mut rig = Rig::new(&two_cards());
    let p = rig.panel(r(1));
    rig.press_and_move(pos2(p.center().x, p.max.y - 40.0));
    assert!(!rig.world.is_dragging());
}

#[test]
fn the_close_helper_closes_the_component() {
    let mut rig = Rig::new(&two_cards());
    let p = rig.panel(r(1));
    // «×» прижат к правому краю шапки (внутренний отступ 8).
    rig.click(pos2(p.max.x - 8.0 - 10.0, p.min.y + 8.0 + HEADER_H / 2.0));
    assert!(rig.world.find(r(1)).is_none(), "компонент закрыт");
    assert!(rig.world.find(r(2)).is_some());
}

#[test]
fn inside_a_tab_stack_the_header_is_not_a_handle() {
    let mut rig = Rig::new(&DockLayout::tabs([r(1), r(2)]).active(1));
    let p = rig.panel(r(2));
    // Шапка активной вкладки лежит под таб-баром: смотрим ровно на неё.
    rig.press_and_move(pos2(p.center().x, p.min.y + 8.0 + HEADER_H / 2.0));
    assert!(!rig.world.is_dragging(), "ручка вкладки — в таб-баре");
}

// ---------------------------------------------------------------- зазор и ресайз

fn ratio(rig: &Rig) -> f32 {
    let DockLayout::Split { ratios, .. } = rig.world.snapshot() else {
        panic!("ожидался Split")
    };
    ratios[0]
}

#[test]
fn neighbours_are_separated_by_exactly_the_style_gap() {
    let rig = Rig::new(&two_cards());
    let gap = rig.panel(r(2)).min.x - rig.panel(r(1)).max.x;
    assert!((gap - DockStyle::default().gap).abs() < 0.01, "{gap}");
}

#[test]
fn the_resize_zone_is_wider_than_the_visible_gap() {
    let style = DockStyle::default();
    let extra = (style.resize_hit - style.gap) / 2.0;
    assert!(extra >= 1.0, "зона ресайза должна выходить за зазор");

    // Нажатие на 1 px внутри соседней панели всё ещё берёт разделитель.
    let mut rig = Rig::new(&two_cards());
    let b = rig.panel(r(2));
    rig.press_and_move(pos2(b.min.x + extra - 1.0, b.center().y));
    assert!(ratio(&rig) > 0.5, "{}", ratio(&rig));
    assert!(!rig.world.is_dragging(), "компонент не потянулся");
}

#[test]
fn pressing_further_inside_the_panel_does_not_resize() {
    let style = DockStyle::default();
    let mut rig = Rig::new(&two_cards());
    let b = rig.panel(r(2));
    let x = b.min.x + (style.resize_hit - style.gap) / 2.0 + 6.0;
    rig.press_and_move(pos2(x, b.max.y - 40.0));
    assert!((ratio(&rig) - 0.5).abs() < 0.001, "{}", ratio(&rig));
}

// ---------------------------------------------------------------- отмена drag-а в своём слоте

#[test]
fn releasing_an_embedded_component_over_its_own_slot_cancels_instead_of_splitting_the_host() {
    let mut rig = Rig::new(&DockLayout::leaf(ComponentRef::new(HOST, 0)));
    let host = rig.world.find(ComponentRef::new(HOST, 0)).expect("хозяин есть");
    rig.world
        .apply(DockOp::Embed {
            host: Target::Id(host),
            slot: SLOT,
            comp: r(1),
            name: None,
        })
        .expect("встроили");
    for _ in 0..3 {
        rig.frame(vec![]);
    }
    let before = format!("{:?}", rig.world.snapshot());

    // Берём карточку за пустое место её шапки (во встроенном слоте без отступа) и двигаем
    // внутри того же слота.
    let panel = rig.panel(r(1));
    let from = pos2(panel.center().x, panel.min.y + HEADER_H / 2.0);
    rig.press_and_move(from);
    assert!(rig.world.is_dragging(), "drag начался");
    assert!(
        rig.world.preview().is_none(),
        "над своим слотом ничего не предлагается: ни split хозяина, ни embed"
    );

    let to = from + vec2(24.0, 6.0);
    rig.frame(vec![Rig::button(to, false)]);
    rig.frame(vec![]);
    assert!(!rig.world.is_dragging());
    assert_eq!(before, format!("{:?}", rig.world.snapshot()), "раскладка не изменилась");
}

// ---------------------------------------------------------------- ID разделителей

fn nested_ratios(rig: &Rig) -> (f32, f32) {
    let DockLayout::Split { children, .. } = rig.world.snapshot() else {
        panic!("ожидался внешний Split")
    };
    let ratio = |n: &DockLayout| match n {
        DockLayout::Split { ratios, .. } => ratios[0],
        other => panic!("ожидался вложенный Split, а не {other:?}"),
    };
    (ratio(&children[0]), ratio(&children[1]))
}

/// Вложенные сплиты одной формы раньше получали одинаковые ID разделителей (у «братьев» общий
/// `ui.id()`): egui красил «два виджета с одним ID», а тянулся не тот разделитель.
#[test]
fn dividers_of_sibling_nested_splits_do_not_share_an_id() {
    let layout = DockLayout::hsplit(
        &[0.5],
        vec![
            DockLayout::vsplit(&[0.5], vec![DockLayout::leaf(r(1)), DockLayout::leaf(r(2))]),
            DockLayout::vsplit(&[0.5], vec![DockLayout::leaf(r(3)), DockLayout::leaf(r(4))]),
        ],
    );
    let mut rig = Rig::new(&layout);
    let (c3, c4) = (rig.panel(r(3)), rig.panel(r(4)));
    let on_right_divider = pos2(c3.center().x, (c3.max.y + c4.min.y) / 2.0);

    rig.press_and_move(on_right_divider);
    rig.frame(vec![Rig::button(on_right_divider, false)]);

    let (left, right) = nested_ratios(&rig);
    assert!((left - 0.5).abs() < 0.001, "левый сплит не должен двигаться: {left}");
    assert!(right != 0.5, "правый сплит должен был сдвинуться: {right}");
}
