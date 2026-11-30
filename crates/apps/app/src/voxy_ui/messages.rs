//! Оконная модель ленты сообщений — чистая логика без egui и `DataManager`.
//!
//! Идея: менеджер хранит **главную копию** сообщений беседы ([`Master`]), а панель чата
//! держит [`WindowView`] — три соседних окна по [`WINDOW_SIZE`] сообщений. Рисуется то окно,
//! где находится пользователь, а соседние уже подготовлены, поэтому прокрутка вверх/вниз
//! не ждёт данных. При прокрутке окна сдвигаются: освободившееся место занимает новое окно,
//! запрошенное у менеджера, а ушедшее отбрасывается.
//!
//! Менеджер уведомляет только тех, кто держит нужное окно:
//! - новое сообщение в конец → [`WindowView::on_append`]: если вью держит последнее (неполное)
//!   окно, сообщение кладётся в его первый свободный слот, иначе вью его просто игнорирует
//!   и подхватит при следующем [`WindowView::sync`];
//! - изменение сообщения → [`WindowView::on_update`]: заменяется слот только в том окне,
//!   которое содержит это сообщение;
//! - подгрузка истории или удаление сдвигают индексы → [`WindowView::invalidate`].
//!
//! Вью, которую перестали рисовать, просто удаляется владельцем — и менеджер перестаёт
//! её уведомлять (см. `DataManager::prune_message_views`).
//!
//! Ещё здесь живёт геометрия ленты ([`HeightCache`], [`ScrollTracker`]): полоса прокрутки
//! "притворяется", что сообщений больше, чем в окнах, и не прыгает при смене окон.

use std::hash::Hash;
use std::sync::Arc;

use indexmap::IndexMap;
use rustc_hash::FxHashMap;

/// Сообщений в одном окне.
pub const WINDOW_SIZE: usize = 20;
/// Окон, которые держит вью (pre, current, post).
pub const WINDOW_COUNT: usize = 3;
/// Оценка высоты сообщения (px), пока ни одно не измерено.
pub const DEFAULT_MESSAGE_HEIGHT: f32 = 80.0;

/// Главная копия сообщений беседы в хронологическом порядке (индекс 0 — самое старое).
pub type Master<Id, T> = IndexMap<Id, Arc<T>>;

// ---------------------------------------------------------------------------
// Окно
// ---------------------------------------------------------------------------

/// Фиксированный кусок из [`WINDOW_SIZE`] сообщений. Заполненные слоты — всегда префикс:
/// единственное неполное окно — последнее, и новые сообщения занимают в нём первый `None`.
#[derive(Debug)]
pub struct MessageWindow<T> {
    start_idx: usize,
    slots: [Option<Arc<T>>; WINDOW_SIZE],
}

impl<T> Clone for MessageWindow<T> {
    fn clone(&self) -> Self {
        Self {
            start_idx: self.start_idx,
            slots: self.slots.clone(),
        }
    }
}

impl<T> MessageWindow<T> {
    fn new(start_idx: usize) -> Self {
        Self {
            start_idx,
            slots: std::array::from_fn(|_| None),
        }
    }

    /// Окно №`win_no` по текущему мастеру; `None`, если в нём нет ни одного сообщения.
    pub fn from_master<Id, S>(master: &IndexMap<Id, Arc<T>, S>, win_no: usize) -> Option<Self> {
        let start = win_no.checked_mul(WINDOW_SIZE)?;
        if start >= master.len() {
            return None;
        }
        let mut window = Self::new(start);
        for (offset, slot) in window.slots.iter_mut().enumerate() {
            match master.get_index(start + offset) {
                Some((_, item)) => *slot = Some(Arc::clone(item)),
                None => break,
            }
        }
        Some(window)
    }

    /// Индекс первого сообщения окна в мастере.
    pub fn start_idx(&self) -> usize {
        self.start_idx
    }

    /// Индекс сразу за последним заполненным слотом.
    pub fn end_idx(&self) -> usize {
        self.start_idx + self.filled()
    }

    pub fn filled(&self) -> usize {
        self.slots.iter().take_while(|s| s.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.slots[0].is_none()
    }

    pub fn iter_filled(&self) -> impl Iterator<Item = &Arc<T>> {
        self.slots.iter().map_while(Option::as_ref)
    }

    /// Заполненные слоты вместе с их индексами в мастере.
    pub fn iter_indexed(&self) -> impl Iterator<Item = (usize, &Arc<T>)> {
        let start = self.start_idx;
        self.iter_filled()
            .enumerate()
            .map(move |(offset, item)| (start + offset, item))
    }

    pub fn get(&self, idx: usize) -> Option<&Arc<T>> {
        let offset = idx.checked_sub(self.start_idx)?;
        self.slots.get(offset)?.as_ref()
    }

    /// Положить сообщение в первый свободный слот. `false`, если окно заполнено.
    fn push(&mut self, item: Arc<T>) -> bool {
        match self.slots.iter_mut().find(|s| s.is_none()) {
            Some(slot) => {
                *slot = Some(item);
                true
            }
            None => false,
        }
    }

    /// Заменить уже заполненный слот сообщения с индексом `idx`.
    fn replace(&mut self, idx: usize, item: Arc<T>) {
        let slot = idx
            .checked_sub(self.start_idx)
            .and_then(|offset| self.slots.get_mut(offset));
        if let Some(slot) = slot.filter(|s| s.is_some()) {
            *slot = Some(item);
        }
    }
}

// ---------------------------------------------------------------------------
// Вью из трёх окон
// ---------------------------------------------------------------------------

/// Три соседних окна, которые держит одна панель чата.
/// `wins[k]` — окно номер `base_no + k` (или `None`, если такого окна в мастере нет).
#[derive(Debug)]
pub struct WindowView<T> {
    base_no: usize,
    wins: [Option<Arc<MessageWindow<T>>>; WINDOW_COUNT],
    built: bool,
}

impl<T> Default for WindowView<T> {
    fn default() -> Self {
        Self {
            base_no: 0,
            wins: [None, None, None],
            built: false,
        }
    }
}

impl<T> WindowView<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Окна по порядку pre → current → post (`None` — такого окна нет).
    pub fn windows(&self) -> &[Option<Arc<MessageWindow<T>>>; WINDOW_COUNT] {
        &self.wins
    }

    /// `[start, end)` — диапазон индексов мастера, покрытый удерживаемыми окнами.
    pub fn span(&self) -> Option<(usize, usize)> {
        let first = self.wins.iter().flatten().next()?;
        let last = self.wins.iter().flatten().last()?;
        Some((first.start_idx(), last.end_idx()))
    }

    /// Сообщения, которые держит вью, больше не соответствуют мастеру
    /// (подгрузка истории, удаление) — перестроить при следующем [`WindowView::sync`].
    pub fn invalidate(&mut self) {
        self.wins = [None, None, None];
        self.built = false;
    }

    /// Привести окна в соответствие с позицией пользователя (`anchor_idx` — индекс сообщения
    /// у верхнего края видимой области). Окна, оставшиеся в зоне, переиспользуются без
    /// копирования; освободившееся место занимает новое окно из мастера, ушедшие
    /// отбрасываются. Возвращает `true`, если набор окон изменился.
    pub fn sync<Id, S>(&mut self, master: &IndexMap<Id, Arc<T>, S>, anchor_idx: usize) -> bool {
        let len = master.len();
        if len == 0 {
            let changed = self.wins.iter().any(Option::is_some) || !self.built;
            self.invalidate();
            self.built = true;
            return changed;
        }

        let last_no = (len - 1) / WINDOW_SIZE;
        let cur_no = anchor_idx.min(len - 1) / WINDOW_SIZE;
        // Текущее окно в центре, но у краёв берём три окна подряд.
        let new_base = cur_no
            .saturating_sub(1)
            .min(last_no.saturating_sub(WINDOW_COUNT - 1));

        let was_built = self.built;
        let old_base = self.base_no;
        let mut old = std::mem::take(&mut self.wins);
        let mut changed = !was_built;

        for k in 0..WINDOW_COUNT {
            let no = new_base + k;
            if no > last_no {
                continue;
            }
            let reused = if was_built {
                no.checked_sub(old_base)
                    .filter(|old_k| *old_k < WINDOW_COUNT)
                    .and_then(|old_k| old[old_k].take())
            } else {
                None
            };
            match reused {
                Some(window) => self.wins[k] = Some(window),
                None => {
                    self.wins[k] = MessageWindow::from_master(master, no).map(Arc::new);
                    changed = true;
                }
            }
        }

        // Что осталось в `old` — окна, ушедшие из зоны: отбрасываем.
        changed |= old.iter().any(Option::is_some);
        self.base_no = new_base;
        self.built = true;
        changed
    }

    /// В конец мастера добавлено сообщение с индексом `idx` (уже лежит в `master`).
    /// Если вью держит окно с этим индексом — сообщение занимает его первый `None`;
    /// если вью "в низу" и окно следующее по порядку — создаётся новое окно.
    /// Иначе вью далеко от конца и ничего не делает: свежие сообщения подхватит `sync`.
    pub fn on_append<Id, S>(&mut self, master: &IndexMap<Id, Arc<T>, S>, idx: usize) {
        if !self.built {
            return;
        }
        let no = idx / WINDOW_SIZE;
        let Some(k) = no.checked_sub(self.base_no).filter(|k| *k < WINDOW_COUNT) else {
            return;
        };
        let Some((_, item)) = master.get_index(idx) else {
            return;
        };
        match &mut self.wins[k] {
            Some(window) => {
                let in_sync = idx == window.end_idx();
                if in_sync {
                    Arc::make_mut(window).push(Arc::clone(item));
                } else {
                    // Окно разошлось с мастером — самолечение.
                    self.wins[k] = MessageWindow::from_master(master, no).map(Arc::new);
                }
            }
            None => {
                if k == 0 || self.wins[k - 1].is_some() {
                    self.wins[k] = MessageWindow::from_master(master, no).map(Arc::new);
                }
            }
        }
    }

    /// Сообщение с индексом `idx` изменилось в мастере. Обновляется только окно,
    /// которое его содержит.
    pub fn on_update(&mut self, idx: usize, item: &Arc<T>) {
        if !self.built {
            return;
        }
        let Some(k) = (idx / WINDOW_SIZE)
            .checked_sub(self.base_no)
            .filter(|k| *k < WINDOW_COUNT)
        else {
            return;
        };
        if let Some(window) = &mut self.wins[k] {
            Arc::make_mut(window).replace(idx, Arc::clone(item));
        }
    }
}

// ---------------------------------------------------------------------------
// Показанный диапазон
// ---------------------------------------------------------------------------

/// Насколько близко к краю показанного диапазона (в сообщениях) должен подойти пользователь,
/// чтобы ему показали следующую порцию из уже подготовленных окон.
pub const REVEAL_MARGIN: usize = WINDOW_SIZE / 2;

/// Диапазон индексов мастера `[start, end)`, который пользователь уже "видел". Только он
/// формирует длину полосы прокрутки: окна prefetch лежат в памяти, но в длину не входят,
/// пока пользователь не подошёл к границе. Показанное остаётся в длине и после выгрузки окон.
pub type Reveal = (usize, usize);

/// Первый показ: последняя порция сообщений (вью открывается внизу ленты).
pub fn initial_reveal(len: usize) -> Reveal {
    (len.saturating_sub(WINDOW_SIZE), len)
}

/// Расширить показанный диапазон, если пользователь подошёл к его границе ближе
/// [`REVEAL_MARGIN`]: открывается ещё одна порция из `held` (диапазон, который уже загружен
/// окнами), поэтому показ мгновенный. Видимые сообщения (`first_visible..=last_visible`)
/// всегда входят в результат.
pub fn extend_reveal(
    revealed: Reveal,
    first_visible: usize,
    last_visible: usize,
    held: (usize, usize),
) -> Reveal {
    let (mut start, mut end) = revealed;
    start = start.min(first_visible);
    end = end.max(last_visible + 1);

    if first_visible < start + REVEAL_MARGIN {
        start = start.saturating_sub(WINDOW_SIZE).max(held.0).min(start);
    }
    if last_visible + REVEAL_MARGIN >= end {
        end = (end + WINDOW_SIZE).min(held.1).max(end);
    }
    (start, end)
}

// ---------------------------------------------------------------------------
// Высоты сообщений
// ---------------------------------------------------------------------------

/// Измеренные высоты сообщений (по `Id`) для конкретной ширины ленты.
/// Нужны, чтобы спейсеры вокруг окон совпадали с реальным размером сообщений.
#[derive(Debug)]
pub struct HeightCache<Id> {
    known: FxHashMap<Id, f32>,
    sum: f64,
    width: f32,
}

impl<Id> Default for HeightCache<Id> {
    fn default() -> Self {
        Self {
            known: FxHashMap::default(),
            sum: 0.0,
            width: 0.0,
        }
    }
}

impl<Id: Hash + Eq + Copy> HeightCache<Id> {
    /// Высоты зависят от переноса строк, то есть от ширины: при её изменении кэш сбрасывается.
    pub fn set_width(&mut self, width: f32) {
        if (width - self.width).abs() > 1.0 {
            self.known.clear();
            self.sum = 0.0;
            self.width = width;
        }
    }

    pub fn record(&mut self, id: Id, height: f32) {
        if !height.is_finite() || height <= 0.0 {
            return;
        }
        match self.known.insert(id, height) {
            Some(old) => self.sum += f64::from(height - old),
            None => self.sum += f64::from(height),
        }
    }

    /// Средняя измеренная высота (оценка для ещё не виденных сообщений).
    pub fn avg(&self) -> f32 {
        if self.known.is_empty() {
            DEFAULT_MESSAGE_HEIGHT
        } else {
            (self.sum / self.known.len() as f64) as f32
        }
    }

    pub fn is_known(&self, id: &Id) -> bool {
        self.known.contains_key(id)
    }

    /// Measured height of a message (`None` if not seen yet).
    pub fn get(&self, id: &Id) -> Option<f32> {
        self.known.get(id).copied()
    }

    pub fn height_of(&self, id: &Id) -> f32 {
        self.known.get(id).copied().unwrap_or_else(|| self.avg())
    }

    /// Суммарная высота сообщений мастера с индексами `[from, to)`.
    pub fn range_height<T, S>(
        &self,
        master: &IndexMap<Id, Arc<T>, S>,
        from: usize,
        to: usize,
    ) -> f32 {
        let to = to.min(master.len());
        (from..to)
            .map(|i| {
                master
                    .get_index(i)
                    .map_or(0.0, |(id, _)| self.height_of(id))
            })
            .sum()
    }
}

// ---------------------------------------------------------------------------
// Компенсация прокрутки
// ---------------------------------------------------------------------------

/// Результат конца кадра ленты.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameOutcome<Id> {
    /// Первое видимое сообщение — по нему выбираются окна на следующем кадре.
    pub anchor: Option<Id>,
    /// Последнее видимое сообщение — по нему решается, пора ли показать следующую порцию.
    pub last_visible: Option<Id>,
    /// Смещение прокрутки, которое надо выставить на следующем кадре.
    pub scroll_to: Option<f32>,
}

/// Следит, чтобы видимые сообщения не "уезжали", когда над ними меняется высота контента
/// (сдвиг окон, подгрузка истории, уточнение оценок высоты).
#[derive(Debug)]
pub struct ScrollTracker<Id> {
    /// Якорь предыдущего кадра: id и его верхняя координата в контенте.
    anchor: Option<(Id, f32)>,
}

impl<Id> Default for ScrollTracker<Id> {
    fn default() -> Self {
        Self { anchor: None }
    }
}

impl<Id: Copy + PartialEq> ScrollTracker<Id> {
    /// `positions` — `(id, top, bottom)` всех отрисованных за кадр сообщений в координатах
    /// контента, `offset` — текущее смещение прокрутки, `viewport_h` — высота видимой области,
    /// `at_bottom` — прижаты ли к низу
    /// (там компенсировать не нужно: лента сама следует за концом), `applied_shift` —
    /// сдвиг, который уже был скомпенсирован в начале этого кадра (до отрисовки).
    /// Здесь остаётся только невязка: то, что не удалось предсказать заранее.
    pub fn end_frame(
        &mut self,
        positions: &[(Id, f32, f32)],
        offset: f32,
        viewport_h: f32,
        at_bottom: bool,
        applied_shift: f32,
    ) -> FrameOutcome<Id> {
        let mut effective = offset;
        let mut scroll_to = None;

        if !at_bottom
            && let Some((prev_id, prev_y)) = self.anchor
            && let Some(&(_, y, _)) = positions.iter().find(|p| p.0 == prev_id)
        {
            let shift = y - prev_y - applied_shift;
            if shift.abs() > 0.5 {
                effective = (offset + shift).max(0.0);
                scroll_to = Some(effective);
            }
        }

        let first_visible = positions
            .iter()
            .find(|p| p.2 > effective)
            .or_else(|| positions.last());
        self.anchor = first_visible.map(|p| (p.0, p.1));
        let viewport_bottom = effective + viewport_h;
        let last_visible = positions
            .iter()
            .rev()
            .find(|p| p.1 < viewport_bottom)
            .or_else(|| positions.first());
        FrameOutcome {
            anchor: first_visible.map(|p| p.0),
            last_visible: last_visible.map(|p| p.0),
            scroll_to,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type M = Master<u32, String>;

    /// Id сообщений начинаются с большого числа, чтобы было куда подгружать историю.
    const BASE: u32 = 100_000;

    fn master(n: usize) -> M {
        let mut m = M::new();
        for i in 0..n {
            let id = BASE + i as u32;
            m.insert(id, Arc::new(format!("m{id}")));
        }
        m
    }

    fn append(m: &mut M) -> usize {
        let id = m.last().map_or(BASE, |(k, _)| k + 1);
        m.insert(id, Arc::new(format!("m{id}")));
        m.len() - 1
    }

    /// Дописать `n` старых сообщений в начало (как подгрузка истории).
    fn prepend(m: &mut M, n: usize) {
        let first = *m.keys().next().expect("не пусто");
        let mut new = M::new();
        for i in 0..n {
            let id = first - (n - i) as u32;
            new.insert(id, Arc::new(format!("m{id}")));
        }
        new.extend(m.drain(..));
        *m = new;
    }

    fn view_at(m: &M, anchor: usize) -> WindowView<String> {
        let mut v = WindowView::new();
        v.sync(m, anchor);
        v
    }

    /// Окна вью — ровно те же сообщения, что в мастере (указатель в указатель).
    fn assert_mirrors(v: &WindowView<String>, m: &M) {
        for (k, win) in v.windows().iter().enumerate() {
            let no = v.base_no + k;
            let expected = MessageWindow::from_master(m, no);
            match (win, expected) {
                (None, None) => {}
                (Some(w), Some(e)) => {
                    assert_eq!(w.start_idx(), e.start_idx(), "окно {no}");
                    assert_eq!(w.filled(), e.filled(), "окно {no}");
                    for idx in w.start_idx()..w.end_idx() {
                        let (_, item) = m.get_index(idx).expect("есть в мастере");
                        let held = w.get(idx).expect("есть в окне");
                        assert!(Arc::ptr_eq(held, item), "устарел слот idx={idx}");
                    }
                }
                (w, e) => panic!(
                    "окно {no}: вью {:?}, мастер {:?}",
                    w.as_ref().map(|w| w.start_idx()),
                    e.map(|w| w.start_idx())
                ),
            }
        }
    }

    fn starts(v: &WindowView<String>) -> Vec<Option<usize>> {
        v.windows()
            .iter()
            .map(|w| w.as_ref().map(|w| w.start_idx()))
            .collect()
    }

    // ---- окно ----

    #[test]
    fn window_fills_prefix_and_reports_partial_tail() {
        let m = master(25);
        let w = MessageWindow::from_master(&m, 1).expect("окно есть");
        assert_eq!((w.start_idx(), w.filled(), w.end_idx()), (20, 5, 25));
        assert_eq!(w.iter_filled().count(), 5);
        assert_eq!(w.get(24).map(|s| s.as_str()), Some("m100024"));
        assert!(w.get(25).is_none() && w.get(19).is_none());
        assert!(MessageWindow::from_master(&m, 2).is_none());
        assert!(MessageWindow::<String>::from_master(&M::new(), 0).is_none());
    }

    #[test]
    fn window_push_takes_first_none_and_refuses_when_full() {
        let m = master(25);
        let mut w = MessageWindow::from_master(&m, 1).expect("окно есть");
        assert!(w.push(Arc::new("x".into())));
        assert_eq!(w.filled(), 6);
        assert_eq!(w.get(25).map(|s| s.as_str()), Some("x"));

        let mut full = MessageWindow::from_master(&master(40), 0).expect("окно есть");
        assert!(!full.push(Arc::new("y".into())));
    }

    // ---- sync ----

    #[test]
    fn sync_on_empty_master_holds_nothing() {
        let v = view_at(&M::new(), 0);
        assert_eq!(starts(&v), [None, None, None]);
        assert_eq!(v.span(), None);
    }

    #[test]
    fn sync_small_chat_has_single_partial_window() {
        let m = master(5);
        let v = view_at(&m, 4);
        assert_eq!(starts(&v), [Some(0), None, None]);
        assert_eq!(v.span(), Some((0, 5)));
        assert_mirrors(&v, &m);
    }

    #[test]
    fn sync_at_tail_holds_last_three_windows_last_one_partial() {
        let m = master(65); // окна 0..=3, в последнем 5 сообщений
        let v = view_at(&m, 64);
        assert_eq!(starts(&v), [Some(20), Some(40), Some(60)]);
        assert_eq!(v.span(), Some((20, 65)));
        assert_mirrors(&v, &m);
    }

    #[test]
    fn sync_in_the_middle_centres_current_window() {
        let m = master(200);
        let v = view_at(&m, 95); // окно 4 → [3, 4, 5]
        assert_eq!(starts(&v), [Some(60), Some(80), Some(100)]);
        let v = view_at(&m, 0); // край: три окна подряд от начала
        assert_eq!(starts(&v), [Some(0), Some(20), Some(40)]);
    }

    #[test]
    fn sync_same_position_changes_nothing() {
        let m = master(200);
        let mut v = view_at(&m, 95);
        assert!(!v.sync(&m, 95));
        assert!(!v.sync(&m, 99)); // всё ещё окно 4
    }

    #[test]
    fn scrolling_down_reuses_two_windows_and_builds_one() {
        let m = master(200);
        let mut v = view_at(&m, 95);
        let before: Vec<_> = v.windows().iter().flatten().cloned().collect();

        assert!(v.sync(&m, 105)); // окно 5 → [4, 5, 6]
        assert_eq!(starts(&v), [Some(80), Some(100), Some(120)]);
        let after = v.windows();
        assert!(
            Arc::ptr_eq(after[0].as_ref().expect("есть"), &before[1]),
            "cur → pre"
        );
        assert!(
            Arc::ptr_eq(after[1].as_ref().expect("есть"), &before[2]),
            "post → cur"
        );
        assert_mirrors(&v, &m);
    }

    #[test]
    fn scrolling_up_reuses_two_windows_and_builds_one() {
        let m = master(200);
        let mut v = view_at(&m, 95);
        let before: Vec<_> = v.windows().iter().flatten().cloned().collect();

        assert!(v.sync(&m, 75)); // окно 3 → [2, 3, 4]
        assert_eq!(starts(&v), [Some(40), Some(60), Some(80)]);
        let after = v.windows();
        assert!(
            Arc::ptr_eq(after[1].as_ref().expect("есть"), &before[0]),
            "pre → cur"
        );
        assert!(
            Arc::ptr_eq(after[2].as_ref().expect("есть"), &before[1]),
            "cur → post"
        );
        assert_mirrors(&v, &m);
    }

    #[test]
    fn far_jump_rebuilds_everything() {
        let m = master(400);
        let mut v = view_at(&m, 395);
        let old: Vec<_> = v.windows().iter().flatten().cloned().collect();
        assert!(v.sync(&m, 10));
        assert_eq!(starts(&v), [Some(0), Some(20), Some(40)]);
        for (new, old) in v.windows().iter().flatten().zip(&old) {
            assert!(!Arc::ptr_eq(new, old));
        }
        assert_mirrors(&v, &m);
    }

    #[test]
    fn dropped_windows_are_released() {
        let m = master(200);
        let mut v = view_at(&m, 95);
        let dropped = Arc::downgrade(v.windows()[2].as_ref().expect("post есть"));
        v.sync(&m, 75); // post ушёл из зоны
        assert!(
            dropped.upgrade().is_none(),
            "ушедшее окно не должно удерживаться"
        );
    }

    // ---- новое сообщение ----

    #[test]
    fn append_goes_into_first_none_of_the_tail_window() {
        let mut m = master(65);
        let mut v = view_at(&m, 64);
        let idx = append(&mut m); // 65-е сообщение
        v.on_append(&m, idx);
        assert_eq!(v.span(), Some((20, 66)));
        assert_mirrors(&v, &m);

        for _ in 0..10 {
            let idx = append(&mut m);
            v.on_append(&m, idx);
        }
        assert_eq!(v.windows()[2].as_ref().map(|w| w.filled()), Some(16));
        assert_mirrors(&v, &m);
    }

    #[test]
    fn append_after_full_tail_window_opens_next_window_when_it_fits() {
        // мастер из двух полных окон: вью держит [0, 1], место для третьего есть
        let mut m = master(40);
        let mut v = view_at(&m, 39);
        assert_eq!(starts(&v), [Some(0), Some(20), None]);
        let idx = append(&mut m);
        v.on_append(&m, idx);
        assert_eq!(starts(&v), [Some(0), Some(20), Some(40)]);
        assert_mirrors(&v, &m);
    }

    #[test]
    fn append_beyond_the_three_windows_is_ignored_until_sync() {
        let mut m = master(80); // окна 0..=3, последнее полное
        let mut v = view_at(&m, 79); // [1, 2, 3]
        let idx = append(&mut m); // начинает окно 4 → k = 3, вью не в низу
        v.on_append(&m, idx);
        assert_eq!(v.span(), Some((20, 80)), "вью игнорирует");
        v.sync(&m, 79);
        assert_mirrors(&v, &m);
    }

    #[test]
    fn append_is_ignored_by_a_view_far_from_the_tail() {
        let mut m = master(300);
        let mut v = view_at(&m, 10);
        let snapshot = starts(&v);
        let idx = append(&mut m);
        v.on_append(&m, idx);
        assert_eq!(starts(&v), snapshot);
        assert_mirrors(&v, &m);
    }

    // ---- изменение сообщения ----

    #[test]
    fn update_replaces_only_the_slot_in_the_holding_window() {
        let mut m = master(200);
        let mut v = view_at(&m, 95);
        let other = Arc::clone(v.windows()[0].as_ref().expect("есть"));

        let new = Arc::new("changed".to_string());
        m.insert(BASE + 90, Arc::clone(&new)); // тот же ключ — значение заменено, порядок сохранён
        v.on_update(90, &new);

        let win = v.windows()[1].as_ref().expect("есть");
        assert_eq!(win.get(90).map(|s| s.as_str()), Some("changed"));
        assert!(
            Arc::ptr_eq(v.windows()[0].as_ref().expect("есть"), &other),
            "соседнее окно не тронуто"
        );
        assert_mirrors(&v, &m);
    }

    #[test]
    fn update_outside_held_windows_is_ignored() {
        let mut m = master(200);
        let mut v = view_at(&m, 95);
        let new = Arc::new("changed".to_string());
        m.insert(BASE + 3, Arc::clone(&new));
        v.on_update(3, &new);
        assert_mirrors(&v, &m);
        // при следующем попадании в зону окно соберётся уже со свежим значением
        v.sync(&m, 10);
        assert_eq!(
            v.windows()[0]
                .as_ref()
                .and_then(|w| w.get(3))
                .map(|s| s.as_str()),
            Some("changed")
        );
    }

    // ---- подгрузка истории ----

    #[test]
    fn prepend_invalidates_and_rebuilds_around_the_anchor_message() {
        let mut m = master(100);
        let mut v = view_at(&m, 25);
        let anchor_id = *m.get_index(25).expect("есть").0;

        prepend(&mut m, 40);
        v.invalidate();
        let anchor_idx = m.get_index_of(&anchor_id).expect("якорь жив");
        assert_eq!(anchor_idx, 65);
        assert!(v.sync(&m, anchor_idx));
        assert_mirrors(&v, &m);
        assert!(
            v.span()
                .is_some_and(|(a, b)| a <= anchor_idx && anchor_idx < b)
        );
    }

    // ---- произвольные последовательности ----

    #[test]
    fn random_operations_keep_view_in_sync_with_master() {
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        let mut rnd = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };

        let mut m = master(7);
        let mut v = WindowView::new();
        let mut anchor_id = *m.get_index(0).expect("есть").0;
        for step in 0..3000 {
            match rnd(10) {
                0..=3 => {
                    let idx = append(&mut m);
                    v.on_append(&m, idx);
                }
                4..=5 => {
                    let idx = rnd(m.len());
                    let new = Arc::new(format!("u{step}"));
                    let id = *m.get_index(idx).expect("есть").0;
                    m.insert(id, Arc::clone(&new));
                    v.on_update(idx, &new);
                }
                6 if m.len() < 600 => {
                    prepend_dedup(&mut m, 1 + rnd(30));
                    v.invalidate();
                }
                _ => {
                    let idx = m.get_index_of(&anchor_id).unwrap_or(0);
                    let target = (idx + rnd(120)).saturating_sub(40).min(m.len() - 1);
                    v.sync(&m, target);
                    anchor_id = *m.get_index(target).expect("есть").0;
                    assert_mirrors(&v, &m);
                }
            }
        }
    }

    /// `prepend`, который не уходит в отрицательные id.
    fn prepend_dedup(m: &mut M, n: usize) {
        let first = *m.keys().next().expect("не пусто");
        let n = n.min(first as usize);
        if n > 0 {
            prepend(m, n);
        }
    }

    // ---- показанный диапазон ----

    #[test]
    fn initial_reveal_is_the_last_window_worth_of_messages() {
        assert_eq!(initial_reveal(0), (0, 0));
        assert_eq!(initial_reveal(5), (0, 5));
        assert_eq!(initial_reveal(20), (0, 20));
        assert_eq!(
            initial_reveal(65),
            (45, 65),
            "не выровнено по окнам: видно ровно 20 сообщений"
        );
    }

    #[test]
    fn reveal_does_not_grow_while_the_user_is_far_from_the_edges() {
        let r = extend_reveal((100, 160), 120, 128, (80, 200));
        assert_eq!(r, (100, 160));
    }

    #[test]
    fn reveal_grows_upwards_when_the_user_gets_close_to_the_top() {
        let r = extend_reveal((100, 160), 105, 113, (80, 200));
        assert_eq!(r, (80, 160));
    }

    #[test]
    fn reveal_grows_downwards_when_the_user_gets_close_to_the_bottom() {
        let r = extend_reveal((100, 160), 140, 152, (80, 200));
        assert_eq!(r, (100, 180));
    }

    #[test]
    fn reveal_only_opens_what_the_windows_already_hold() {
        // окно выше ещё не загружено: показывать нечего
        assert_eq!(extend_reveal((100, 160), 101, 109, (100, 200)), (100, 160));
        // ниже загружено лишь частично
        assert_eq!(extend_reveal((100, 160), 150, 158, (80, 170)), (100, 170));
    }

    #[test]
    fn reveal_never_leaves_the_loaded_range_and_always_covers_the_visible_messages() {
        assert_eq!(
            extend_reveal((0, 20), 2, 12, (0, 40)),
            (0, 40),
            "верх уже у нуля, снизу подошли к краю"
        );
        assert_eq!(extend_reveal((20, 40), 22, 30, (0, 40)), (0, 40));
        // видимое вне показанного (якорь улетел) — диапазон расширяется до него
        let r = extend_reveal((100, 120), 40, 48, (20, 80));
        assert!(r.0 <= 40 && r.1 >= 49, "{r:?}");
    }

    #[test]
    fn reveal_after_many_steps_stays_contiguous_and_monotone() {
        let mut r = initial_reveal(400);
        let mut prev = r;
        // пользователь медленно идёт к началу ленты, окна следуют за ним
        for first in (0..380usize).rev().step_by(3) {
            let held = (
                first.saturating_sub(WINDOW_SIZE) / WINDOW_SIZE * WINDOW_SIZE,
                (first / WINDOW_SIZE + 2) * WINDOW_SIZE,
            );
            r = extend_reveal(r, first, first + 8, held);
            assert!(
                r.0 <= prev.0 && r.1 >= prev.1,
                "диапазон сузился: {prev:?} → {r:?}"
            );
            assert!(r.0 <= first && first + 8 < r.1.max(first + 9));
            prev = r;
        }
        assert_eq!(r.0, 0, "дошли до самого начала");
    }

    #[test]
    fn window_iter_indexed_reports_master_indices() {
        let m = master(25);
        let w = MessageWindow::from_master(&m, 1).expect("окно есть");
        let idx: Vec<usize> = w.iter_indexed().map(|(i, _)| i).collect();
        assert_eq!(idx, (20..25).collect::<Vec<_>>());
    }

    // ---- высоты ----

    #[test]
    fn height_cache_uses_average_for_unknown_messages() {
        let m = master(10);
        let mut h = HeightCache::<u32>::default();
        assert_eq!(h.avg(), DEFAULT_MESSAGE_HEIGHT);
        assert_eq!(h.range_height(&m, 0, 3), 3.0 * DEFAULT_MESSAGE_HEIGHT);

        h.record(BASE, 100.0);
        h.record(BASE + 1, 200.0);
        assert_eq!(h.avg(), 150.0);
        assert_eq!(h.range_height(&m, 0, 3), 100.0 + 200.0 + 150.0);

        h.record(BASE + 1, 300.0); // перемер
        assert_eq!(h.avg(), 200.0);
        assert_eq!(
            h.range_height(&m, 8, 100),
            400.0,
            "хвост обрезается по длине мастера"
        );
        assert_eq!(h.range_height(&m, 5, 5), 0.0);
    }

    #[test]
    fn height_cache_ignores_garbage_and_resets_on_width_change() {
        let mut h = HeightCache::<u32>::default();
        h.record(0, f32::NAN);
        h.record(1, -5.0);
        h.record(2, 0.0);
        assert_eq!(h.avg(), DEFAULT_MESSAGE_HEIGHT);

        h.set_width(500.0);
        h.record(0, 90.0);
        h.set_width(500.4); // в пределах пикселя
        assert_eq!(h.height_of(&0), 90.0);
        h.set_width(420.0);
        assert_eq!(h.height_of(&0), DEFAULT_MESSAGE_HEIGHT);
    }

    // ---- компенсация прокрутки ----

    type Pos = (u32, f32, f32);

    fn column(first_top: f32, ids: std::ops::Range<u32>) -> Vec<Pos> {
        ids.enumerate()
            .map(|(i, id)| {
                (
                    id,
                    first_top + 100.0 * i as f32,
                    first_top + 100.0 * (i + 1) as f32,
                )
            })
            .collect()
    }

    #[test]
    fn tracker_picks_first_message_crossing_the_viewport_top() {
        let mut t = ScrollTracker::<u32>::default();
        let out = t.end_frame(&column(0.0, 10..20), 250.0, 300.0, false, 0.0);
        assert_eq!(
            out,
            FrameOutcome {
                anchor: Some(12),
                last_visible: Some(15), // область 250..550px доходит до сообщения 15
                scroll_to: None
            }
        );
    }

    #[test]
    fn tracker_leaves_user_scrolling_alone() {
        let mut t = ScrollTracker::<u32>::default();
        t.end_frame(&column(0.0, 10..20), 250.0, 300.0, false, 0.0);
        let out = t.end_frame(&column(0.0, 10..20), 420.0, 300.0, false, 0.0);
        assert_eq!(out.scroll_to, None);
        assert_eq!(out.anchor, Some(14));
    }

    #[test]
    fn tracker_cancels_content_growing_above_the_anchor() {
        let mut t = ScrollTracker::<u32>::default();
        t.end_frame(&column(0.0, 10..20), 250.0, 300.0, false, 0.0); // якорь 12 на y=200
        // над якорем появилось 600px (подгруженное окно)
        let out = t.end_frame(&column(600.0, 10..20), 250.0, 300.0, false, 0.0);
        assert_eq!(out.scroll_to, Some(850.0));
        // на следующем кадре якорь на том же месте экрана (y=800, offset=850 → 200-250 как раньше)
        let out = t.end_frame(&column(600.0, 10..20), 850.0, 300.0, false, 0.0);
        assert_eq!(out.scroll_to, None);
        assert_eq!(out.anchor, Some(12));
    }

    #[test]
    fn tracker_leaves_only_the_unpredicted_remainder() {
        let mut t = ScrollTracker::<u32>::default();
        t.end_frame(&column(0.0, 10..20), 250.0, 300.0, false, 0.0);
        // контент над якорем вырос на 600px, из них 550px скомпенсированы до отрисовки
        let out = t.end_frame(&column(600.0, 10..20), 800.0, 300.0, false, 550.0);
        assert_eq!(out.scroll_to, Some(850.0), "осталось 50px невязки");
        // всё предсказано — ничего не делаем
        let mut t = ScrollTracker::<u32>::default();
        t.end_frame(&column(0.0, 10..20), 250.0, 300.0, false, 0.0);
        let out = t.end_frame(&column(600.0, 10..20), 850.0, 300.0, false, 600.0);
        assert_eq!(out.scroll_to, None);
    }

    #[test]
    fn tracker_clamps_negative_target_to_zero() {
        let mut t = ScrollTracker::<u32>::default();
        t.end_frame(&column(500.0, 10..15), 520.0, 300.0, false, 0.0);
        let out = t.end_frame(&column(0.0, 10..15), 20.0, 300.0, false, 0.0);
        assert_eq!(out.scroll_to, Some(0.0));
    }

    #[test]
    fn tracker_does_nothing_at_bottom_or_when_anchor_left_the_windows() {
        let mut t = ScrollTracker::<u32>::default();
        t.end_frame(&column(0.0, 10..20), 250.0, 300.0, false, 0.0);
        let out = t.end_frame(&column(600.0, 10..20), 250.0, 300.0, true, 0.0);
        assert_eq!(out.scroll_to, None, "у низа ленту ведёт stick_to_bottom");

        let mut t = ScrollTracker::<u32>::default();
        t.end_frame(&column(0.0, 10..20), 250.0, 300.0, false, 0.0);
        let out = t.end_frame(&column(0.0, 40..50), 250.0, 300.0, false, 0.0);
        assert_eq!(out.scroll_to, None, "якоря нет среди отрисованных");
        assert_eq!(out.anchor, Some(42));
    }

    #[test]
    fn tracker_with_no_messages_has_no_anchor() {
        let mut t = ScrollTracker::<u32>::default();
        let out = t.end_frame(&[], 0.0, 300.0, false, 0.0);
        assert_eq!(
            out,
            FrameOutcome {
                anchor: None,
                last_visible: None,
                scroll_to: None
            }
        );
    }
}
