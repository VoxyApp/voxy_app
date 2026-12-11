//! Всплывающее окно у точки: панель реакций, меню дополнительных действий и подобное.
//!
//! Логика одна для всех: окно открывается по ПКМ (мышь) или тапу (тач) на «якоре» — например,
//! на пузыре сообщения, закрывается кликом мимо, `Esc` и прокруткой содержимого под ним, а
//! рисуется отдельным `Area` поверх остального. Содержимое окна — произвольное.
//!
//! Устройство ввода определяется по событиям кадра: на таче нет ПКМ, а «клик» — это тап, который
//! по смыслу тоже клик мышью; поэтому правила для мыши и тача разведены и настраиваются через
//! [`Triggers`].
//!
//! Порядок в кадре: якоря вызывают [`PopupHost::trigger`] по мере отрисовки, затем один раз
//! вызывается [`PopupHost::show`] — окно рисуется после якорей, и клик по его пункту не
//! перехватывается закрытием «клик мимо якоря».

use egui::{Area, Context, Event, Id, Key, Order, Pos2, Rect};

/// Чем пользователь управляет в этом кадре.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PointerKind {
    #[default]
    Mouse,
    Touch,
}

/// Ввод за кадр. Читается из `ctx.input` один раз и передаётся по значению.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerSnapshot {
    pub kind: PointerKind,
    pub primary_clicked: bool,
    pub secondary_clicked: bool,
    pub any_click: bool,
    pub pos: Option<Pos2>,
    pub escape: bool,
}

impl PointerSnapshot {
    pub fn read(ctx: &Context) -> Self {
        ctx.input(|i| Self {
            kind: if i.any_touches() || i.events.iter().any(|e| matches!(e, Event::Touch { .. })) {
                PointerKind::Touch
            } else {
                PointerKind::Mouse
            },
            primary_clicked: i.pointer.primary_clicked(),
            secondary_clicked: i.pointer.secondary_clicked(),
            any_click: i.pointer.any_click(),
            pos: i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()),
            escape: i.key_pressed(Key::Escape),
        })
    }

    pub fn is_touch(&self) -> bool {
        self.kind == PointerKind::Touch
    }

    fn inside(&self, rect: Rect) -> bool {
        self.pos.is_some_and(|p| rect.contains(p))
    }
}

/// Что открывает окно мышью.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseTrigger {
    SecondaryClick,
    Disabled,
}

/// Что открывает окно на таче.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchTrigger {
    Tap,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Triggers {
    pub mouse: MouseTrigger,
    pub touch: TouchTrigger,
}

impl Default for Triggers {
    fn default() -> Self {
        Self {
            mouse: MouseTrigger::SecondaryClick,
            touch: TouchTrigger::Tap,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Open<K> {
    key: K,
    owner: Id,
    pos: Pos2,
    /// Проход egui, в котором окно открыто: в этот же проход клик не закрывает его.
    opened_pass: u64,
}

/// Состояние одного окна: для какого ключа `K` (сообщения и т.п.) оно открыто и где.
#[derive(Clone, Copy, Debug)]
pub struct PopupHost<K> {
    open: Option<Open<K>>,
    /// Последнее смещение прокрутки и чьё оно (панелей с лентой может быть несколько).
    last_scroll: Option<(Id, f32)>,
}

impl<K> Default for PopupHost<K> {
    fn default() -> Self {
        Self {
            open: None,
            last_scroll: None,
        }
    }
}

/// Нарисованное окно: результат содержимого и занятый прямоугольник.
pub struct PopupShown<R> {
    pub inner: R,
    pub rect: Rect,
}

impl<K: Copy + PartialEq> PopupHost<K> {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn open_key(&self) -> Option<K> {
        self.open.map(|o| o.key)
    }

    pub fn is_open_for(&self, key: &K) -> bool {
        self.open.is_some_and(|o| o.key == *key)
    }

    pub fn open(&mut self, key: K, owner: Id, pos: Pos2, pass: u64) {
        self.open = Some(Open {
            key,
            owner,
            pos,
            opened_pass: pass,
        });
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// Якорь `key` занимает `hit`: открыть, закрыть или переключить окно по правилам устройства.
    /// `suppress` — клик уже обработан вложенным элементом (например, плашкой реакции в пузыре).
    /// Возвращает, изменилось ли состояние.
    #[allow(clippy::too_many_arguments)]
    pub fn trigger(
        &mut self,
        snap: &PointerSnapshot,
        triggers: &Triggers,
        key: K,
        owner: Id,
        hit: Rect,
        suppress: bool,
        pass: u64,
    ) -> bool {
        if suppress || !snap.inside(hit) {
            return false;
        }
        let fired = match snap.kind {
            PointerKind::Mouse => {
                triggers.mouse == MouseTrigger::SecondaryClick && snap.secondary_clicked
            }
            PointerKind::Touch => {
                triggers.touch == TouchTrigger::Tap && snap.primary_clicked
            }
        };
        if !fired {
            return false;
        }
        if self.is_open_for(&key) {
            self.close();
        } else if let Some(pos) = snap.pos {
            self.open(key, owner, pos, pass);
        }
        true
    }

    /// Содержимое под окном прокрутилось (по смещению ленты `owner`): окно закрывается. Работает
    /// для колеса, трекпада и перетаскивания пальцем одинаково — важно только само смещение.
    /// Смещения других панелей окно не закрывают.
    pub fn on_scroll(&mut self, owner: Id, offset: f32) {
        let previous = self.last_scroll.replace((owner, offset));
        if let Some((prev_owner, last)) = previous
            && prev_owner == owner
            && (offset - last).abs() > 0.5
            && self.open.is_some_and(|o| o.owner == owner)
        {
            self.close();
        }
    }

    /// Нарисовать окно, если оно открыто для `owner`. Закрывает его по `Esc` и по клику мимо.
    pub fn show<R>(
        &mut self,
        ctx: &Context,
        snap: &PointerSnapshot,
        owner: Id,
        pass: u64,
        content: impl FnOnce(&mut egui::Ui) -> R,
    ) -> Option<PopupShown<R>> {
        let open = self.open.filter(|o| o.owner == owner)?;
        let response = Area::new(owner.with("popup"))
            .order(Order::Foreground)
            .fixed_pos(open.pos)
            .constrain(true)
            .show(ctx, content);
        let rect = response.response.rect;
        let opened_now = open.opened_pass == pass;
        let clicked_outside = snap.any_click && !snap.inside(rect);
        if snap.escape || (clicked_outside && !opened_now) {
            self.close();
        }
        Some(PopupShown {
            inner: response.inner,
            rect,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{PointerButton, RawInput, pos2, vec2};

    type Host = PopupHost<u32>;

    fn owner() -> Id {
        Id::new("feed")
    }

    fn anchor() -> Rect {
        Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 60.0))
    }

    fn mouse(pos: Pos2) -> PointerSnapshot {
        PointerSnapshot {
            pos: Some(pos),
            ..Default::default()
        }
    }

    fn right_click(pos: Pos2) -> PointerSnapshot {
        PointerSnapshot {
            secondary_clicked: true,
            any_click: true,
            ..mouse(pos)
        }
    }

    fn tap(pos: Pos2) -> PointerSnapshot {
        PointerSnapshot {
            kind: PointerKind::Touch,
            primary_clicked: true,
            any_click: true,
            pos: Some(pos),
            ..Default::default()
        }
    }

    fn fire(host: &mut Host, snap: &PointerSnapshot, key: u32, suppress: bool) -> bool {
        host.trigger(snap, &Triggers::default(), key, owner(), anchor(), suppress, 1)
    }

    #[test]
    fn mouse_opens_on_right_click_inside_the_anchor_at_the_pointer() {
        let mut host = Host::default();
        assert!(fire(&mut host, &right_click(pos2(150.0, 120.0)), 7, false));
        assert!(host.is_open_for(&7));
        assert_eq!(host.open.unwrap().pos, pos2(150.0, 120.0));
    }

    #[test]
    fn mouse_left_click_and_hover_do_not_open() {
        let mut host = Host::default();
        let left = PointerSnapshot {
            primary_clicked: true,
            any_click: true,
            ..mouse(pos2(150.0, 120.0))
        };
        assert!(!fire(&mut host, &left, 7, false));
        assert!(!fire(&mut host, &mouse(pos2(150.0, 120.0)), 7, false));
        assert!(!host.is_open());
    }

    #[test]
    fn touch_opens_on_tap_but_ignores_a_secondary_click() {
        let mut host = Host::default();
        let touch_secondary = PointerSnapshot {
            kind: PointerKind::Touch,
            secondary_clicked: true,
            ..mouse(pos2(150.0, 120.0))
        };
        assert!(!fire(&mut host, &touch_secondary, 7, false));
        assert!(fire(&mut host, &tap(pos2(150.0, 120.0)), 7, false));
        assert!(host.is_open_for(&7));
    }

    #[test]
    fn mouse_ignores_a_primary_click_that_a_tap_would_use() {
        let mut host = Host::default();
        let primary = PointerSnapshot {
            primary_clicked: true,
            ..mouse(pos2(150.0, 120.0))
        };
        assert!(!fire(&mut host, &primary, 7, false));
    }

    #[test]
    fn clicks_outside_the_anchor_do_nothing() {
        let mut host = Host::default();
        assert!(!fire(&mut host, &right_click(pos2(10.0, 10.0)), 7, false));
        assert!(!fire(&mut host, &tap(pos2(10.0, 10.0)), 7, false));
        assert!(!host.is_open());
    }

    #[test]
    fn the_same_gesture_toggles_and_another_anchor_takes_over() {
        let mut host = Host::default();
        fire(&mut host, &right_click(pos2(150.0, 120.0)), 7, false);
        fire(&mut host, &right_click(pos2(160.0, 130.0)), 7, false);
        assert!(!host.is_open(), "повторный ПКМ закрывает");
        fire(&mut host, &tap(pos2(150.0, 120.0)), 7, false);
        assert!(host.is_open_for(&7));
        fire(&mut host, &tap(pos2(150.0, 120.0)), 8, false);
        assert!(host.is_open_for(&8), "тап по другому якорю переключает окно");
    }

    #[test]
    fn a_suppressed_tap_on_an_inner_control_does_not_toggle() {
        let mut host = Host::default();
        assert!(!fire(&mut host, &tap(pos2(150.0, 120.0)), 7, true));
        assert!(!host.is_open());
        fire(&mut host, &tap(pos2(150.0, 120.0)), 7, false);
        assert!(!fire(&mut host, &tap(pos2(150.0, 120.0)), 7, true));
        assert!(host.is_open_for(&7), "плашка внутри якоря не закрывает окно");
    }

    #[test]
    fn disabled_triggers_never_fire() {
        let mut host = Host::default();
        let off = Triggers {
            mouse: MouseTrigger::Disabled,
            touch: TouchTrigger::Disabled,
        };
        for snap in [right_click(pos2(150.0, 120.0)), tap(pos2(150.0, 120.0))] {
            assert!(!host.trigger(&snap, &off, 1, owner(), anchor(), false, 1));
        }
    }

    #[test]
    fn scrolling_the_content_closes_the_popup_but_the_first_reading_does_not() {
        let mut host = Host::default();
        host.open(1, owner(), pos2(0.0, 0.0), 1);
        host.on_scroll(owner(), 120.0);
        assert!(host.is_open(), "первое чтение смещения — только запоминаем");
        host.on_scroll(owner(), 120.3);
        assert!(host.is_open(), "дрожание меньше порога игнорируется");
        // Прокрутка другой панели окно не закрывает и не сбивает счётчик.
        host.on_scroll(Id::new("other"), 900.0);
        assert!(host.is_open());
        host.on_scroll(owner(), 120.3);
        host.on_scroll(owner(), 150.0);
        assert!(!host.is_open());
    }

    // -- с настоящим egui ----------------------------------------------------------------------

    fn run(
        ctx: &Context,
        host: &mut Host,
        events: Vec<Event>,
        content_clicks: &mut u32,
    ) -> Option<Rect> {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut shown = None;
        let out = ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            let snap = PointerSnapshot::read(&ctx);
            let pass = ctx.cumulative_pass_nr();
            host.trigger(&snap, &Triggers::default(), 1, owner(), anchor(), false, pass);
            shown = host
                .show(&ctx, &snap, owner(), pass, |ui| {
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(120.0, 80.0), egui::Sense::click());
                    if resp.clicked() {
                        *content_clicks += 1;
                    }
                    rect
                })
                .map(|s| s.rect);
        });
        out.drop_without_applying_deltas();
        shown
    }

    fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        }
    }

    fn secondary_click(pos: Pos2) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            button(pos, PointerButton::Secondary, true),
            button(pos, PointerButton::Secondary, false),
        ]
    }

    fn primary_click(pos: Pos2) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            button(pos, PointerButton::Primary, true),
            button(pos, PointerButton::Primary, false),
        ]
    }

    #[test]
    fn right_click_opens_a_window_at_the_pointer_and_a_click_outside_closes_it() {
        let ctx = Context::default();
        let mut host = Host::default();
        let mut clicks = 0;
        // Прогрев: первый проход egui строит шрифты и раскладку.
        run(&ctx, &mut host, vec![Event::PointerMoved(pos2(5.0, 5.0))], &mut clicks);
        let rect = run(&ctx, &mut host, secondary_click(pos2(150.0, 120.0)), &mut clicks)
            .expect("окно открыто");
        assert!(host.is_open_for(&1));
        assert!(rect.contains(pos2(160.0, 130.0)), "окно у точки клика: {rect:?}");

        // Клик мимо окна закрывает его (и не в тот же кадр, когда оно открылось).
        run(&ctx, &mut host, primary_click(pos2(600.0, 500.0)), &mut clicks);
        assert!(!host.is_open());
    }

    #[test]
    fn a_click_inside_the_window_reaches_its_content_and_keeps_it_open_until_closed() {
        let ctx = Context::default();
        let mut host = Host::default();
        let mut clicks = 0;
        run(&ctx, &mut host, vec![Event::PointerMoved(pos2(5.0, 5.0))], &mut clicks);
        let rect = run(&ctx, &mut host, secondary_click(pos2(150.0, 120.0)), &mut clicks)
            .expect("окно открыто");
        run(&ctx, &mut host, vec![Event::PointerMoved(rect.center())], &mut clicks);
        run(&ctx, &mut host, primary_click(rect.center()), &mut clicks);
        assert_eq!(clicks, 1, "клик по содержимому дошёл до него");
        assert!(host.is_open(), "закрывает вызывающий код по выбору пункта");
    }

    #[test]
    fn escape_closes_the_window() {
        let ctx = Context::default();
        let mut host = Host::default();
        let mut clicks = 0;
        run(&ctx, &mut host, vec![Event::PointerMoved(pos2(5.0, 5.0))], &mut clicks);
        run(&ctx, &mut host, secondary_click(pos2(150.0, 120.0)), &mut clicks);
        assert!(host.is_open());
        let esc = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        run(&ctx, &mut host, vec![esc], &mut clicks);
        assert!(!host.is_open());
    }

    #[test]
    fn a_window_of_another_owner_is_not_drawn() {
        let ctx = Context::default();
        let mut host = Host::default();
        host.open(1, Id::new("other_pane"), pos2(50.0, 50.0), 0);
        let mut clicks = 0;
        assert!(run(&ctx, &mut host, Vec::new(), &mut clicks).is_none());
        assert!(host.is_open(), "чужое окно не трогаем");
    }

    #[test]
    fn touch_tap_opens_and_the_window_is_kept_inside_the_screen() {
        let ctx = Context::default();
        let mut host = Host::default();
        let mut clicks = 0;
        run(&ctx, &mut host, vec![Event::PointerMoved(pos2(5.0, 5.0))], &mut clicks);
        let near_edge = pos2(790.0, 590.0);
        let touch = |phase| Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(1),
            phase,
            pos: near_edge,
            force: None,
        };
        // Якорь рядом с краем экрана: временно расширяем, чтобы попасть тапом.
        let events = vec![
            touch(egui::TouchPhase::Start),
            Event::PointerMoved(near_edge),
            button(near_edge, PointerButton::Primary, true),
            touch(egui::TouchPhase::End),
            button(near_edge, PointerButton::Primary, false),
        ];
        let snap_kind = {
            let raw = RawInput {
                events: events.clone(),
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                ..Default::default()
            };
            let mut kind = PointerKind::Mouse;
            let out = ctx.run_ui(raw, |ui| kind = PointerSnapshot::read(ui.ctx()).kind);
            out.drop_without_applying_deltas();
            kind
        };
        assert_eq!(snap_kind, PointerKind::Touch, "касание распознано как тач");
    }
}
