//! Сегментированное ограниченное хранилище сообщений беседы — чистая логика без egui,
//! `DataManager` и сети.
//!
//! Раньше главная копия беседы была одним непрерывным куском «от самого старого загруженного
//! до самого нового» и только росла: подгрузка умела лишь `Before(cursor)`, поэтому выгрузить
//! середину или хвост было нельзя. Здесь беседа — набор **сегментов**:
//!
//! - сегмент — непрерывный по `sequence` отрезок истории (`IndexMap` + параллельный `Vec`
//!   sequence), поэтому [`crate::voxy_ui::messages::WindowView`] работает на нём без изменений;
//! - у сегмента две границы ([`Edge`]): `Open` — за ней есть ещё сообщения (их можно догрузить
//!   по [`Position`] крайнего сообщения), `Closed` — это настоящий край истории;
//! - **хвост** — сегмент с `newer == Closed`. Новые сообщения всегда идут в него;
//! - [`SegmentedMaster::evict`] режет всё, что далеко от якорей панелей и от хвоста, и
//!   возвращает id выгруженных сообщений, чтобы вызывающий почистил свои кэши;
//! - страницы приходят с [`Origin`] — откуда запрошены. Страница `Before(c)`/`After(c)` для уже
//!   выгруженного `c` — **запоздавшая** ([`Ingest::Stale`]) и отбрасывается, а не плодит сироту.
//!
//! Размер ограничен конфигом ([`StoreConfig`]): лимит — порог, при превышении которого
//! срабатывает выгрузка; радиус и хвост — до чего режем.

use std::hash::Hash;
use std::sync::Arc;

use indexmap::IndexMap;
use rustc_hash::{FxHashMap, FxHashSet};

/// Меньше этого радиус быть не может: три окна по 20 сообщений должны помещаться вокруг якоря.
pub const MIN_KEEP_RADIUS: usize = 60;

/// Числовой идентификатор сегмента. Стабилен, пока сегмент жив (слияние оставляет ключ
/// самого раннего из слитых).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SegmentKey(u32);

impl SegmentKey {
    #[inline]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Граница сегмента.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// За границей есть ещё сообщения, их можно догрузить.
    Open,
    /// Это край истории: дальше сообщений нет.
    Closed,
}

impl Edge {
    #[inline]
    fn from_more(more: bool) -> Self {
        if more { Self::Open } else { Self::Closed }
    }
}

/// Позиция сообщения в беседе — курсор для запроса соседней страницы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position<Id> {
    pub sequence: i64,
    pub id: Id,
}

/// Лимиты хранилища одной беседы. Вынесены в конфиг (позже — пункт настроек приложения).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreConfig {
    /// Порог: пока в беседе не больше сообщений, ничего не выгружается.
    pub max_messages: usize,
    /// Сколько сообщений оставлять по обе стороны от якоря панели при выгрузке.
    pub keep_radius: usize,
    /// Сколько последних сообщений хвоста оставлять всегда.
    pub tail_keep: usize,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            max_messages: 600,
            keep_radius: 100,
            // Не меньше окон панели, прижатой к низу (3 окна по 20 сообщений).
            tail_keep: 100,
        }
    }
}

impl StoreConfig {
    /// Без выгрузки: для демо-источника, который не умеет перечитывать выгруженное.
    pub const fn unbounded() -> Self {
        Self {
            max_messages: usize::MAX / 4,
            keep_radius: MIN_KEEP_RADIUS,
            tail_keep: MIN_KEEP_RADIUS,
        }
    }

    /// Привести значения к рабочим: радиус не меньше [`MIN_KEEP_RADIUS`], порог не меньше
    /// того, что остаётся после выгрузки одной панели (иначе выгрузка срабатывала бы вхолостую).
    pub fn sanitized(mut self) -> Self {
        self.keep_radius = self.keep_radius.max(MIN_KEEP_RADIUS);
        self.max_messages = self
            .max_messages
            .max(2 * self.keep_radius + 1 + self.tail_keep);
        self
    }
}

/// Непрерывный отрезок истории.
#[derive(Debug)]
pub struct Segment<Id, T> {
    items: IndexMap<Id, Arc<T>>,
    /// Параллельно `items`: sequence каждого сообщения, строго по возрастанию.
    seqs: Vec<i64>,
    older: Edge,
    newer: Edge,
    epoch: u64,
}

impl<Id: Copy + Eq + Hash, T> Segment<Id, T> {
    fn empty(older: Edge, newer: Edge) -> Self {
        Self {
            items: IndexMap::new(),
            seqs: Vec::new(),
            older,
            newer,
            epoch: 0,
        }
    }

    fn from_sorted(
        run: impl ExactSizeIterator<Item = (Id, i64, Arc<T>)>,
        older: Edge,
        newer: Edge,
        epoch: u64,
    ) -> Self {
        let mut items = IndexMap::with_capacity(run.len());
        let mut seqs = Vec::with_capacity(run.len());
        for (id, seq, item) in run {
            items.insert(id, item);
            seqs.push(seq);
        }
        Self {
            items,
            seqs,
            older,
            newer,
            epoch,
        }
    }

    /// Сообщения сегмента в хронологическом порядке (то, что принимает `WindowView::sync`).
    #[inline]
    pub fn items(&self) -> &IndexMap<Id, Arc<T>> {
        &self.items
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[inline]
    pub fn older(&self) -> Edge {
        self.older
    }

    #[inline]
    pub fn newer(&self) -> Edge {
        self.newer
    }

    /// Растёт при каждом сдвиге индексов (вставка спереди или в середину, выгрузка спереди,
    /// удаление, слияние). Не растёт при добавлении в конец. Вью сравнивает и при отличии
    /// делает `invalidate`.
    #[inline]
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn first_position(&self) -> Option<Position<Id>> {
        let (id, _) = self.items.get_index(0)?;
        Some(Position {
            sequence: *self.seqs.first()?,
            id: *id,
        })
    }

    pub fn last_position(&self) -> Option<Position<Id>> {
        let (id, _) = self.items.get_index(self.items.len().checked_sub(1)?)?;
        Some(Position {
            sequence: *self.seqs.last()?,
            id: *id,
        })
    }

    pub fn sequence_at(&self, idx: usize) -> Option<i64> {
        self.seqs.get(idx).copied()
    }
}

/// Откуда запрошена страница.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin<Id> {
    /// Самые свежие сообщения.
    Latest,
    /// Страница старше сообщения `Id`.
    Before(Id),
    /// Страница новее сообщения `Id`.
    After(Id),
    /// Окружение сообщения `Id` (прыжок).
    Around(Id),
}

/// Страница сообщений от источника (кэш или сервер).
#[derive(Debug)]
pub struct Page<Id, T> {
    pub origin: Origin<Id>,
    /// `(id, sequence, сообщение)`; порядок не важен, дубликаты схлопываются (побеждает последний).
    pub items: Vec<(Id, i64, Arc<T>)>,
    /// Есть ли что-то старше самой старой строки страницы.
    pub has_older: bool,
    /// Есть ли что-то новее самой новой строки страницы.
    pub has_newer: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ingest {
    /// Страница для региона, которого уже нет (выгружен после запроса) — отброшена.
    Stale,
    /// Страница влита; это ключ получившегося сегмента.
    Merged(SegmentKey),
}

/// Что стоит догрузить вью, которая держит `[lo, hi)` сегмента.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wants<Id> {
    pub older: Option<Position<Id>>,
    pub newer: Option<Position<Id>>,
}

/// Результат добавления нового сообщения в хвост.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pushed {
    /// Сообщение добавлено в конец сегмента с индексом `idx` (индексы не сдвинулись).
    Appended { key: SegmentKey, idx: usize },
    /// Сообщение вставлено в середину (пришло не по порядку): индексы сдвинулись.
    Inserted { key: SegmentKey, idx: usize },
    /// Сообщение с таким id уже было — заменён payload.
    Replaced { key: SegmentKey, idx: usize },
}

/// Все загруженные сообщения одной беседы.
#[derive(Debug)]
pub struct SegmentedMaster<Id, T> {
    cfg: StoreConfig,
    /// Отсортированы по sequence, не пересекаются.
    segments: Vec<(SegmentKey, Segment<Id, T>)>,
    next_key: u32,
}

impl<Id: Copy + Eq + Hash, T> Default for SegmentedMaster<Id, T> {
    fn default() -> Self {
        Self::new(StoreConfig::default())
    }
}

impl<Id: Copy + Eq + Hash, T> SegmentedMaster<Id, T> {
    pub fn new(cfg: StoreConfig) -> Self {
        Self {
            cfg: cfg.sanitized(),
            segments: Vec::new(),
            next_key: 0,
        }
    }

    pub fn config(&self) -> StoreConfig {
        self.cfg
    }

    pub fn set_config(&mut self, cfg: StoreConfig) {
        self.cfg = cfg.sanitized();
    }

    fn fresh_key(&mut self) -> SegmentKey {
        let key = SegmentKey(self.next_key);
        self.next_key = self.next_key.wrapping_add(1);
        key
    }

    // -- чтение ---------------------------------------------------------------------------

    /// Сколько сообщений загружено в память.
    pub fn total_len(&self) -> usize {
        self.segments.iter().map(|(_, s)| s.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.total_len() == 0
    }

    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    pub fn segments(&self) -> impl ExactSizeIterator<Item = (SegmentKey, &Segment<Id, T>)> {
        self.segments.iter().map(|(k, s)| (*k, s))
    }

    pub fn segment(&self, key: SegmentKey) -> Option<&Segment<Id, T>> {
        self.segments
            .iter()
            .find_map(|(k, s)| (*k == key).then_some(s))
    }

    /// Сегмент, содержащий сообщение. Сегментов единицы, поэтому обход дешёвый.
    pub fn segment_of(&self, id: &Id) -> Option<SegmentKey> {
        self.segments
            .iter()
            .find_map(|(k, s)| s.items.contains_key(id).then_some(*k))
    }

    /// Хвост: сегмент, который доходит до самого нового сообщения беседы.
    pub fn tail(&self) -> Option<SegmentKey> {
        self.segments
            .iter()
            .find_map(|(k, s)| (s.newer == Edge::Closed).then_some(*k))
    }

    pub fn locate(&self, id: &Id) -> Option<(SegmentKey, usize)> {
        self.segments
            .iter()
            .find_map(|(k, s)| s.items.get_index_of(id).map(|i| (*k, i)))
    }

    pub fn get(&self, id: &Id) -> Option<&Arc<T>> {
        self.segments.iter().find_map(|(_, s)| s.items.get(id))
    }

    pub fn contains(&self, id: &Id) -> bool {
        self.segment_of(id).is_some()
    }

    /// Совместимость с прежним `IndexMap`-мастером.
    pub fn contains_key(&self, id: &Id) -> bool {
        self.contains(id)
    }

    /// Все загруженные сообщения по сегментам в хронологическом порядке.
    pub fn iter(&self) -> impl Iterator<Item = (&Id, &Arc<T>)> {
        self.segments.iter().flat_map(|(_, s)| s.items.iter())
    }

    /// Сколько сообщений загружено (как `IndexMap::len`).
    pub fn len(&self) -> usize {
        self.total_len()
    }

    /// Id сообщений всех сегментов по порядку (как `IndexMap::keys`).
    pub fn keys(&self) -> impl Iterator<Item = &Id> {
        self.iter().map(|(id, _)| id)
    }

    /// Сообщения всех сегментов по порядку (как `IndexMap::values`).
    pub fn values(&self) -> impl Iterator<Item = &Arc<T>> {
        self.iter().map(|(_, item)| item)
    }

    /// Последнее загруженное сообщение (самое новое).
    pub fn last(&self) -> Option<(&Id, &Arc<T>)> {
        self.segments
            .iter()
            .rev()
            .find_map(|(_, s)| s.items.last())
    }

    /// Превышен порог, при котором [`evict`](Self::evict) что-то выгрузит.
    pub fn needs_eviction(&self) -> bool {
        self.total_len() > self.cfg.max_messages
    }

    /// Изменяемый доступ к payload (для `Arc::make_mut` при правке). Индексы не меняются.
    pub fn get_mut(&mut self, id: &Id) -> Option<&mut Arc<T>> {
        self.segments
            .iter_mut()
            .find_map(|(_, s)| s.items.get_mut(id))
    }

    /// Какие соседние страницы стоит запросить, если вью держит `[lo, hi)` сегмента `key`
    /// и подходит к границе ближе чем на `margin` сообщений.
    pub fn wants(&self, key: SegmentKey, lo: usize, hi: usize, margin: usize) -> Wants<Id> {
        let Some(seg) = self.segment(key) else {
            return Wants {
                older: None,
                newer: None,
            };
        };
        let older = (seg.older == Edge::Open && lo <= margin)
            .then(|| seg.first_position())
            .flatten();
        let newer = (seg.newer == Edge::Open && hi.saturating_add(margin) >= seg.len())
            .then(|| seg.last_position())
            .flatten();
        Wants { older, newer }
    }

    // -- запись ---------------------------------------------------------------------------

    /// Влить страницу. Запоздавшие страницы (`Before/After` для уже выгруженного сообщения)
    /// отбрасываются.
    pub fn ingest(&mut self, page: Page<Id, T>) -> Ingest {
        let Page {
            origin,
            items,
            has_older,
            has_newer,
        } = page;

        let anchor = match origin {
            Origin::Before(id) | Origin::After(id) => match self.segment_of(&id) {
                Some(key) => Some((key, id)),
                None => return Ingest::Stale,
            },
            Origin::Latest | Origin::Around(_) => None,
        };

        let items = dedupe_sorted(items);
        if items.is_empty() {
            return self.ingest_empty(origin, anchor, has_older, has_newer);
        }

        // Кандидаты на слияние: сегмент-якорь и все, в которых уже лежат строки страницы.
        let mut cand_keys: Vec<SegmentKey> = anchor.map(|(k, _)| k).into_iter().collect();
        // «Последняя» страница всегда продолжается в существующий хвост (например, в локальные
        // сообщения, восстановленные раньше самой страницы): хвост в беседе один.
        if matches!(origin, Origin::Latest)
            && let Some(tail) = self.tail()
        {
            cand_keys.push(tail);
        }
        for (id, _, _) in &items {
            if let Some(k) = self.segment_of(id)
                && !cand_keys.contains(&k)
            {
                cand_keys.push(k);
            }
        }

        let page_first = items.first().map_or(0, |i| i.1);
        let page_last = items.last().map_or(0, |i| i.1);

        let mut cands: Vec<(SegmentKey, Segment<Id, T>)> = Vec::with_capacity(cand_keys.len());
        let mut rest = Vec::with_capacity(self.segments.len());
        for entry in std::mem::take(&mut self.segments) {
            if cand_keys.contains(&entry.0) {
                cands.push(entry);
            } else {
                rest.push(entry);
            }
        }
        self.segments = rest;

        let cand_first = cands.first().and_then(|(_, s)| s.seqs.first().copied());
        let cand_last = cands.last().and_then(|(_, s)| s.seqs.last().copied());
        let older = match (cands.first(), cand_first) {
            (Some((_, s)), Some(first)) if first <= page_first => s.older,
            _ => Edge::from_more(has_older),
        };
        let newer = match (cands.last(), cand_last) {
            (Some((_, s)), Some(last)) if last >= page_last => s.newer,
            _ => Edge::from_more(has_newer),
        };
        let appended_only = cands.len() == 1 && cand_last.is_some_and(|last| page_first > last);
        let epoch = if appended_only {
            cands.first().map_or(0, |(_, s)| s.epoch)
        } else {
            cands
                .iter()
                .map(|(_, s)| s.epoch)
                .max()
                .map_or(0, |e| e + 1)
        };
        let key = match cands.first() {
            Some((k, _)) => *k,
            None => self.fresh_key(),
        };

        // Слить: сначала кандидаты, потом страница (страница перекрывает payload).
        let mut merged: IndexMap<Id, (i64, Arc<T>)> = IndexMap::new();
        for (_, seg) in cands {
            for ((id, item), seq) in seg.items.into_iter().zip(seg.seqs) {
                merged.insert(id, (seq, item));
            }
        }
        for (id, seq, item) in items {
            merged.insert(id, (seq, item));
        }
        let mut run: Vec<(Id, i64, Arc<T>)> = merged
            .into_iter()
            .map(|(id, (seq, item))| (id, seq, item))
            .collect();
        run.sort_by_key(|i| i.1);

        let segment = Segment::from_sorted(run.into_iter(), older, newer, epoch);
        self.insert_segment(key, segment);
        Ingest::Merged(key)
    }

    fn ingest_empty(
        &mut self,
        origin: Origin<Id>,
        anchor: Option<(SegmentKey, Id)>,
        has_older: bool,
        has_newer: bool,
    ) -> Ingest {
        match (origin, anchor) {
            (Origin::Before(id), Some((key, _))) => {
                if let Some(seg) = self.segment_mut(key)
                    && seg.first_position().is_some_and(|p| p.id == id)
                {
                    seg.older = Edge::from_more(has_older);
                }
                Ingest::Merged(key)
            }
            (Origin::After(id), Some((key, _))) => {
                if let Some(seg) = self.segment_mut(key)
                    && seg.last_position().is_some_and(|p| p.id == id)
                {
                    seg.newer = Edge::from_more(has_newer);
                }
                Ingest::Merged(key)
            }
            _ => match self.tail() {
                // Пустая «последняя» страница: настоящих сообщений нет, старее хвоста пусто.
                Some(key) => {
                    if matches!(origin, Origin::Latest)
                        && let Some(seg) = self.segment_mut(key)
                    {
                        seg.older = Edge::from_more(has_older);
                    }
                    Ingest::Merged(key)
                }
                None if matches!(origin, Origin::Latest) && !has_older => {
                    let key = self.fresh_key();
                    self.insert_segment(key, Segment::empty(Edge::Closed, Edge::Closed));
                    Ingest::Merged(key)
                }
                None => Ingest::Stale,
            },
        }
    }

    fn segment_mut(&mut self, key: SegmentKey) -> Option<&mut Segment<Id, T>> {
        self.segments
            .iter_mut()
            .find_map(|(k, s)| (*k == key).then_some(s))
    }

    fn insert_segment(&mut self, key: SegmentKey, segment: Segment<Id, T>) {
        self.segments.push((key, segment));
        self.segments
            .sort_by_key(|(_, s)| s.seqs.first().copied().unwrap_or(i64::MAX));
    }

    /// Новое сообщение (отправлено или пришло по шине). Идёт в хвост; если хвоста в памяти
    /// нет (загружена только середина), создаётся новый сегмент с границей `older_if_new`.
    pub fn push_tail(
        &mut self,
        id: Id,
        sequence: i64,
        item: Arc<T>,
        older_if_new: Edge,
    ) -> Pushed {
        if let Some((key, seg)) = self
            .segments
            .iter_mut()
            .find(|(_, s)| s.newer == Edge::Closed)
        {
            let key = *key;
            if let Some(idx) = seg.items.get_index_of(&id) {
                seg.items[idx] = item;
                return Pushed::Replaced { key, idx };
            }
            let last = seg.seqs.last().copied();
            if last.is_none_or(|last| sequence > last) {
                seg.items.insert(id, item);
                seg.seqs.push(sequence);
                return Pushed::Appended {
                    key,
                    idx: seg.items.len() - 1,
                };
            }
            let at = seg.seqs.partition_point(|&s| s < sequence);
            seg.items.shift_insert(at, id, item);
            seg.seqs.insert(at, sequence);
            seg.epoch += 1;
            return Pushed::Inserted { key, idx: at };
        }
        let key = self.fresh_key();
        let segment = Segment::from_sorted(
            std::iter::once((id, sequence, item)),
            older_if_new,
            Edge::Closed,
            0,
        );
        self.insert_segment(key, segment);
        Pushed::Appended { key, idx: 0 }
    }

    /// Убрать сообщение (подмена nonce на канонический id и т.п.). Индексы сдвигаются.
    pub fn remove(&mut self, id: &Id) -> Option<Arc<T>> {
        let pos = self
            .segments
            .iter()
            .position(|(_, s)| s.items.contains_key(id))?;
        let seg = &mut self.segments[pos].1;
        let idx = seg.items.get_index_of(id)?;
        let (_, item) = seg.items.shift_remove_index(idx)?;
        seg.seqs.remove(idx);
        seg.epoch += 1;
        if seg.items.is_empty() && seg.newer != Edge::Closed {
            self.segments.remove(pos);
        }
        Some(item)
    }

    // -- выгрузка -------------------------------------------------------------------------

    /// Выгрузить всё, что далеко от `pins` (якоря и края окон живых панелей) и от хвоста.
    /// Срабатывает, только если загружено больше `max_messages`. Возвращает id выгруженных
    /// сообщений — по ним вызывающий чистит `revisions`, высоты, кэши текста.
    ///
    /// Если пины в одном сегменте далеко друг от друга, сегмент разрезается: у каждого куска
    /// граница на месте разреза становится `Open`.
    pub fn evict(&mut self, pins: &[Id]) -> Vec<Id> {
        if self.total_len() <= self.cfg.max_messages {
            return Vec::new();
        }
        let radius = self.cfg.keep_radius;
        let tail_keep = self.cfg.tail_keep;

        let mut pinned: FxHashMap<SegmentKey, Vec<usize>> = FxHashMap::default();
        for id in pins {
            if let Some((key, idx)) = self.locate(id) {
                pinned.entry(key).or_default().push(idx);
            }
        }

        let old = std::mem::take(&mut self.segments);
        let mut evicted = Vec::new();
        let mut out: Vec<(SegmentKey, Segment<Id, T>)> = Vec::with_capacity(old.len());

        for (key, seg) in old {
            let len = seg.len();
            let mut keep: Vec<(usize, usize)> = pinned
                .get(&key)
                .into_iter()
                .flatten()
                .map(|&i| (i.saturating_sub(radius), (i + radius + 1).min(len)))
                .collect();
            if seg.newer == Edge::Closed && len > 0 {
                keep.push((len.saturating_sub(tail_keep), len));
            }
            let runs = merge_intervals(keep);

            if runs.len() == 1 && runs[0] == (0, len) {
                out.push((key, seg));
                continue;
            }

            let Segment {
                items,
                seqs,
                older,
                newer,
                epoch,
            } = seg;
            let mut rows: Vec<Option<(Id, i64, Arc<T>)>> = items
                .into_iter()
                .zip(seqs)
                .map(|((id, item), seq)| Some((id, seq, item)))
                .collect();

            let mut first = true;
            let mut cursor = 0;
            for (a, b) in runs {
                for row in rows[cursor..a].iter_mut() {
                    if let Some((id, _, _)) = row.take() {
                        evicted.push(id);
                    }
                }
                let run: Vec<(Id, i64, Arc<T>)> =
                    rows[a..b].iter_mut().filter_map(Option::take).collect();
                cursor = b;
                let seg_key = if first {
                    key
                } else {
                    let k = SegmentKey(self.next_key);
                    self.next_key = self.next_key.wrapping_add(1);
                    k
                };
                let run_older = if a == 0 { older } else { Edge::Open };
                let run_newer = if b == len { newer } else { Edge::Open };
                let run_epoch = if a == 0 { epoch } else { epoch + 1 };
                out.push((
                    seg_key,
                    Segment::from_sorted(run.into_iter(), run_older, run_newer, run_epoch),
                ));
                first = false;
            }
            for row in rows[cursor..].iter_mut() {
                if let Some((id, _, _)) = row.take() {
                    evicted.push(id);
                }
            }
        }
        self.segments = out;
        evicted
    }

    /// Проверка внутренних инвариантов (для тестов).
    #[cfg(test)]
    pub(crate) fn assert_invariants(&self) {
        let mut prev_last: Option<i64> = None;
        let mut keys = FxHashSet::default();
        let mut ids = FxHashSet::default();
        for (key, seg) in &self.segments {
            assert!(keys.insert(*key), "ключ сегмента повторяется");
            assert_eq!(seg.items.len(), seg.seqs.len(), "items и seqs разошлись");
            for w in seg.seqs.windows(2) {
                assert!(w[0] < w[1], "sequence не строго возрастает");
            }
            for id in seg.items.keys() {
                assert!(ids.insert(*id), "сообщение лежит в двух сегментах");
            }
            if let (Some(prev), Some(first)) = (prev_last, seg.seqs.first()) {
                assert!(prev < *first, "сегменты пересекаются или не по порядку");
            }
            prev_last = seg.seqs.last().copied().or(prev_last);
        }
        assert!(
            self.segments
                .iter()
                .filter(|(_, s)| s.newer == Edge::Closed)
                .count()
                <= 1,
            "хвост должен быть один"
        );
    }
}

/// Отсортировать по sequence и убрать дубликаты id (побеждает последний).
fn dedupe_sorted<Id: Copy + Eq + Hash, T>(
    mut items: Vec<(Id, i64, Arc<T>)>,
) -> Vec<(Id, i64, Arc<T>)> {
    let mut seen: FxHashSet<Id> = FxHashSet::default();
    let mut unique: Vec<(Id, i64, Arc<T>)> = Vec::with_capacity(items.len());
    while let Some(row) = items.pop() {
        if seen.insert(row.0) {
            unique.push(row);
        }
    }
    unique.sort_by_key(|i| i.1);
    unique
}

/// Объединить пересекающиеся и соприкасающиеся полуинтервалы `[a, b)`.
fn merge_intervals(mut keep: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    keep.retain(|&(a, b)| a < b);
    keep.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(keep.len());
    for (a, b) in keep {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voxy_ui::messages::{WINDOW_SIZE, WindowView};

    type Store = SegmentedMaster<u32, String>;

    fn cfg() -> StoreConfig {
        StoreConfig {
            max_messages: 300,
            keep_radius: 60,
            tail_keep: 20,
        }
    }

    fn store() -> Store {
        Store::new(cfg())
    }

    /// В тестах id сообщения равен его sequence.
    fn rows(from: u32, to: u32) -> Vec<(u32, i64, Arc<String>)> {
        (from..to)
            .map(|n| (n, i64::from(n), Arc::new(format!("m{n}"))))
            .collect()
    }

    fn page(origin: Origin<u32>, from: u32, to: u32, older: bool, newer: bool) -> Page<u32, String> {
        Page {
            origin,
            items: rows(from, to),
            has_older: older,
            has_newer: newer,
        }
    }

    fn only_segment(s: &Store) -> (SegmentKey, &Segment<u32, String>) {
        assert_eq!(s.segment_count(), 1);
        s.segments().next().unwrap()
    }

    fn ids(seg: &Segment<u32, String>) -> Vec<u32> {
        seg.items().keys().copied().collect()
    }

    #[test]
    fn latest_page_creates_the_tail_with_an_open_older_edge() {
        let mut s = store();
        let r = s.ingest(page(Origin::Latest, 940, 1000, true, false));
        let (key, seg) = only_segment(&s);
        assert_eq!(r, Ingest::Merged(key));
        assert_eq!(s.tail(), Some(key));
        assert_eq!((seg.older(), seg.newer()), (Edge::Open, Edge::Closed));
        assert_eq!(seg.len(), 60);
        s.assert_invariants();
    }

    #[test]
    fn before_page_prepends_and_bumps_the_epoch_but_keeps_the_key() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 940, 1000, true, false));
        let (key, seg) = only_segment(&s);
        let epoch = seg.epoch();

        s.ingest(page(Origin::Before(940), 880, 940, true, true));
        let (key2, seg) = only_segment(&s);
        assert_eq!(key, key2);
        assert_eq!(seg.len(), 120);
        assert!(seg.epoch() > epoch, "индексы сдвинулись — вью должны пересобраться");
        assert_eq!(seg.first_position(), Some(Position { sequence: 880, id: 880 }));
        assert_eq!((seg.older(), seg.newer()), (Edge::Open, Edge::Closed));
        s.assert_invariants();
    }

    #[test]
    fn before_page_without_older_closes_the_edge() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 40, 100, true, false));
        s.ingest(page(Origin::Before(40), 0, 40, false, true));
        let (_, seg) = only_segment(&s);
        assert_eq!(seg.older(), Edge::Closed);
        let r = s.ingest(Page {
            origin: Origin::Before(0),
            items: Vec::new(),
            has_older: false,
            has_newer: true,
        });
        assert!(matches!(r, Ingest::Merged(_)));
    }

    #[test]
    fn empty_before_page_closes_the_edge_of_the_segment() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 40, 100, true, false));
        s.ingest(Page {
            origin: Origin::Before(40),
            items: Vec::new(),
            has_older: false,
            has_newer: true,
        });
        assert_eq!(only_segment(&s).1.older(), Edge::Closed);
    }

    #[test]
    fn after_page_extends_a_middle_segment_to_the_tail() {
        let mut s = store();
        s.ingest(page(Origin::Around(500), 470, 530, true, true));
        let (key, seg) = only_segment(&s);
        assert_eq!((seg.older(), seg.newer()), (Edge::Open, Edge::Open));
        assert_eq!(s.tail(), None, "середина — не хвост");
        let epoch = seg.epoch();

        s.ingest(page(Origin::After(529), 530, 590, true, false));
        let (key2, seg) = only_segment(&s);
        assert_eq!(key, key2);
        assert_eq!(seg.len(), 120);
        assert_eq!(seg.epoch(), epoch, "дописывание в конец не сдвигает индексы");
        assert_eq!(s.tail(), Some(key));
        s.assert_invariants();
    }

    #[test]
    fn around_far_from_everything_makes_a_separate_segment() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 940, 1000, true, false));
        s.ingest(page(Origin::Around(300), 270, 330, true, true));
        assert_eq!(s.segment_count(), 2);
        let first = s.segments().next().unwrap().1;
        assert_eq!(first.first_position().unwrap().id, 270, "сегменты по порядку истории");
        s.assert_invariants();
    }

    #[test]
    fn overlapping_page_merges_two_segments() {
        let mut s = store();
        s.ingest(page(Origin::Around(300), 270, 330, true, true));
        s.ingest(page(Origin::Around(400), 370, 430, true, true));
        assert_eq!(s.segment_count(), 2);
        // Страница перекрывает конец первого и начало второго сегмента.
        s.ingest(page(Origin::Around(350), 320, 380, true, true));
        let (_, seg) = only_segment(&s);
        assert_eq!(seg.len(), 160);
        assert_eq!(ids(seg), (270..430).collect::<Vec<_>>());
        s.assert_invariants();
    }

    #[test]
    fn page_replaces_payload_of_an_existing_message() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 0, 10, false, false));
        let new = Arc::new("edited".to_string());
        s.ingest(Page {
            origin: Origin::Around(5),
            items: vec![(5, 5, Arc::clone(&new))],
            has_older: true,
            has_newer: true,
        });
        assert!(Arc::ptr_eq(s.get(&5).unwrap(), &new));
        assert_eq!(s.total_len(), 10);
    }

    #[test]
    fn late_page_for_an_evicted_anchor_is_dropped_not_stored() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 600, 1000, true, false));
        let evicted = s.evict(&[]);
        assert!(!evicted.is_empty());
        let before = s.total_len();

        // Запрос Before(600) ушёл до выгрузки, а 600 уже нет в памяти.
        let r = s.ingest(page(Origin::Before(600), 540, 600, true, true));
        assert_eq!(r, Ingest::Stale);
        assert_eq!(s.total_len(), before);
        s.assert_invariants();
    }

    #[test]
    fn latest_page_merges_into_a_tail_that_holds_only_local_messages() {
        let mut s = store();
        // Локальные сообщения восстановлены раньше первой страницы.
        s.push_tail(9_000, 1 << 60, Arc::new("local".into()), Edge::Open);
        assert_eq!(s.segment_count(), 1);
        s.ingest(page(Origin::Latest, 940, 1000, true, false));
        let (_, seg) = only_segment(&s);
        assert_eq!(seg.len(), 61, "один хвост: страница и локальное сообщение");
        assert_eq!(seg.last_position().unwrap().id, 9_000, "локальные в конце");
        assert_eq!((seg.older(), seg.newer()), (Edge::Open, Edge::Closed));
        s.assert_invariants();
    }

    #[test]
    fn empty_latest_page_closes_the_older_edge_of_a_local_only_tail() {
        let mut s = store();
        s.push_tail(9_000, 1 << 60, Arc::new("local".into()), Edge::Open);
        s.ingest(Page {
            origin: Origin::Latest,
            items: Vec::new(),
            has_older: false,
            has_newer: false,
        });
        let (_, seg) = only_segment(&s);
        assert_eq!(seg.older(), Edge::Closed, "истории нет — граница настоящая");
        assert_eq!(seg.len(), 1);
    }

    #[test]
    fn push_tail_appends_without_shifting_indices() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 0, 50, false, false));
        let epoch = only_segment(&s).1.epoch();
        let r = s.push_tail(50, 50, Arc::new("m50".into()), Edge::Open);
        let (key, seg) = only_segment(&s);
        assert_eq!(r, Pushed::Appended { key, idx: 50 });
        assert_eq!(seg.epoch(), epoch);
        assert_eq!(seg.len(), 51);
    }

    #[test]
    fn push_tail_out_of_order_inserts_in_sequence_order() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 0, 10, false, false));
        s.push_tail(20, 20, Arc::new("m20".into()), Edge::Open);
        let epoch = only_segment(&s).1.epoch();
        let r = s.push_tail(15, 15, Arc::new("m15".into()), Edge::Open);
        assert!(matches!(r, Pushed::Inserted { idx: 10, .. }));
        let (_, seg) = only_segment(&s);
        assert!(seg.epoch() > epoch);
        assert_eq!(ids(seg), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 15, 20]);
        s.assert_invariants();
    }

    #[test]
    fn push_tail_with_the_same_id_replaces_the_payload() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 0, 10, false, false));
        let new = Arc::new("again".to_string());
        let r = s.push_tail(9, 9, Arc::clone(&new), Edge::Open);
        assert!(matches!(r, Pushed::Replaced { idx: 9, .. }));
        assert!(Arc::ptr_eq(s.get(&9).unwrap(), &new));
        assert_eq!(s.total_len(), 10);
    }

    #[test]
    fn push_tail_without_a_loaded_tail_starts_a_new_segment() {
        let mut s = store();
        s.ingest(page(Origin::Around(300), 270, 330, true, true));
        s.push_tail(1000, 1000, Arc::new("new".into()), Edge::Open);
        assert_eq!(s.segment_count(), 2);
        let tail = s.tail().unwrap();
        let seg = s.segment(tail).unwrap();
        assert_eq!((seg.older(), seg.newer()), (Edge::Open, Edge::Closed));
        // Середина осталась нетронутой.
        assert!(s.contains(&300));
        s.assert_invariants();
    }

    #[test]
    fn remove_shifts_indices_and_drops_empty_non_tail_segments() {
        let mut s = store();
        s.ingest(page(Origin::Around(300), 300, 301, true, true));
        let epoch = only_segment(&s).1.epoch();
        assert!(s.remove(&300).is_some());
        assert_eq!(s.segment_count(), 0);
        assert!(s.remove(&300).is_none());

        s.ingest(page(Origin::Latest, 0, 5, false, false));
        let (_, seg) = only_segment(&s);
        let epoch2 = seg.epoch();
        s.remove(&2);
        assert!(only_segment(&s).1.epoch() > epoch2);
        let _ = epoch;
    }

    #[test]
    fn evict_below_the_threshold_does_nothing() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 700, 1000, true, false));
        assert_eq!(s.total_len(), 300);
        assert!(s.evict(&[]).is_empty());
        assert_eq!(s.total_len(), 300);
    }

    #[test]
    fn evict_keeps_only_the_tail_when_nobody_looks() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 600, 1000, true, false));
        let gone = s.evict(&[]);
        let (_, seg) = only_segment(&s);
        assert_eq!(seg.len(), 20, "tail_keep");
        assert_eq!(seg.first_position().unwrap().id, 980);
        assert_eq!(gone.len(), 380);
        assert_eq!(seg.older(), Edge::Open, "за вырезанным есть история");
        assert_eq!(seg.newer(), Edge::Closed);
        s.assert_invariants();
    }

    #[test]
    fn evict_keeps_radius_around_the_pin_and_the_tail() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 600, 1000, true, false));
        let gone = s.evict(&[700]);
        assert_eq!(s.segment_count(), 2, "кусок вокруг якоря и хвост");
        let segs: Vec<_> = s.segments().collect();
        assert_eq!(segs[0].1.first_position().unwrap().id, 640);
        assert_eq!(segs[0].1.last_position().unwrap().id, 760);
        assert_eq!((segs[0].1.older(), segs[0].1.newer()), (Edge::Open, Edge::Open));
        assert_eq!(segs[1].1.first_position().unwrap().id, 980);
        assert_eq!(gone.len(), 400 - 121 - 20);
        assert!(s.contains(&700));
        s.assert_invariants();
    }

    #[test]
    fn evict_merges_runs_when_pin_is_near_the_tail() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 600, 1000, true, false));
        s.evict(&[950]);
        let (_, seg) = only_segment(&s);
        assert_eq!(seg.first_position().unwrap().id, 890);
        assert_eq!(seg.last_position().unwrap().id, 999);
        assert_eq!(seg.newer(), Edge::Closed);
    }

    #[test]
    fn evict_splits_a_segment_between_two_distant_panes() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 600, 1000, true, false));
        s.evict(&[650, 800]);
        let segs: Vec<_> = s.segments().collect();
        assert_eq!(segs.len(), 3);
        assert!(s.contains(&650) && s.contains(&800));
        // Верхняя граница первого куска — настоящая граница сегмента: старше есть история.
        assert_eq!(segs[0].1.older(), Edge::Open);
        // Первый кусок сохранил ключ исходного сегмента.
        assert_eq!(segs[0].0.get(), 0);
        s.assert_invariants();
    }

    #[test]
    fn evict_drops_unpinned_non_tail_segments_entirely() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 940, 1000, true, false));
        s.ingest(page(Origin::Around(300), 100, 400, true, true));
        assert_eq!(s.total_len(), 360);
        let gone = s.evict(&[]);
        assert_eq!(s.segment_count(), 1);
        assert_eq!(gone.len(), 300 + 40);
        assert!(!s.contains(&300));
        s.assert_invariants();
    }

    #[test]
    fn evicting_the_top_marks_older_open_and_bumps_the_epoch() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 0, 400, false, false));
        let epoch = only_segment(&s).1.epoch();
        s.evict(&[390]);
        let (_, seg) = only_segment(&s);
        assert_eq!(seg.first_position().unwrap().id, 330);
        assert_eq!(seg.older(), Edge::Open);
        assert!(seg.epoch() > epoch);
    }

    #[test]
    fn wants_asks_for_the_edge_only_when_the_view_is_close_and_the_edge_is_open() {
        let mut s = store();
        s.ingest(page(Origin::Around(500), 470, 530, true, true));
        let (key, _) = only_segment(&s);
        assert_eq!(
            s.wants(key, 0, 40, 5),
            Wants {
                older: Some(Position { sequence: 470, id: 470 }),
                newer: None,
            }
        );
        assert_eq!(
            s.wants(key, 20, 60, 5),
            Wants {
                older: None,
                newer: Some(Position { sequence: 529, id: 529 }),
            }
        );
        assert_eq!(s.wants(key, 20, 40, 5), Wants { older: None, newer: None });

        s.ingest(page(Origin::Before(470), 0, 470, false, true));
        s.ingest(page(Origin::After(529), 530, 600, true, false));
        let (key, _) = only_segment(&s);
        assert_eq!(s.wants(key, 0, 20, 5), Wants { older: None, newer: None });
    }

    #[test]
    fn config_is_sanitized_to_a_workable_shape() {
        let c = StoreConfig {
            max_messages: 1,
            keep_radius: 3,
            tail_keep: 10,
        }
        .sanitized();
        assert_eq!(c.keep_radius, MIN_KEEP_RADIUS);
        assert!(c.max_messages > 2 * c.keep_radius + c.tail_keep);
    }

    #[test]
    fn window_view_survives_eviction_and_follows_the_anchor() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 600, 1000, true, false));
        let (key, seg) = only_segment(&s);
        let anchor_idx = seg.items().get_index_of(&700).unwrap();
        let mut view = WindowView::new();
        view.sync(seg.items(), anchor_idx);
        let epoch = seg.epoch();

        s.evict(&[700]);
        let (key_after, idx) = s.locate(&700).unwrap();
        assert_eq!(key, key_after, "кусок с якорем сохранил ключ");
        let seg = s.segment(key_after).unwrap();
        assert!(seg.epoch() > epoch);
        view.invalidate();
        view.sync(seg.items(), idx);
        let held: Vec<u32> = view
            .windows()
            .iter()
            .flatten()
            .flat_map(|w| w.iter_filled())
            .map(|m| m[1..].parse().unwrap())
            .collect();
        assert!(held.contains(&700));
        assert!(held.len() <= 3 * WINDOW_SIZE);
    }

    /// Прокрутка вверх «на тысячи сообщений»: панель всегда стоит у верхней границы и
    /// подгружает следующую страницу. Память остаётся ограниченной.
    #[test]
    fn scrolling_up_thousands_of_messages_keeps_residency_bounded() {
        let mut s = store();
        let top: u32 = 5_000;
        s.ingest(page(Origin::Latest, top - 60, top, true, false));
        let mut peak = 0;
        let mut anchor = top - 30;
        loop {
            let (key, idx) = s.locate(&anchor).expect("якорь в памяти");
            let want = s.wants(key, idx.saturating_sub(30), idx + 30, 5);
            let Some(pos) = want.older else { break };
            let from = pos.id.saturating_sub(60);
            s.ingest(page(Origin::Before(pos.id), from, pos.id, from > 0, true));
            // Пользователь продолжает листать вверх: якорь — у новой верхней границы.
            anchor = from + 30;
            s.evict(&[anchor]);
            peak = peak.max(s.total_len());
            s.assert_invariants();
        }
        let limit = s.config().max_messages + 60;
        assert!(peak <= limit, "в памяти {peak} сообщений при лимите {limit}");
        assert!(s.total_len() <= s.config().max_messages, "после выгрузки не выше порога");
        // Дошли до начала истории: верхняя граница честно закрыта.
        let (_, idx) = s.locate(&anchor).unwrap();
        assert!(idx > 0 || s.segments().next().unwrap().1.older() == Edge::Closed);
    }

    /// Резкий перескок: из самого верха в самый низ и обратно. Всё ушедшее догружается
    /// страницами `Around`, а память остаётся в лимите.
    #[test]
    fn jump_to_the_top_and_back_reloads_pages_and_stays_bounded() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 4_940, 5_000, true, false));
        for jump in [10u32, 4_990, 2_500, 4_995] {
            let from = jump.saturating_sub(30);
            let to = (jump + 30).min(5_000);
            s.ingest(page(Origin::Around(jump), from, to, from > 0, to < 5_000));
            s.evict(&[jump]);
            assert!(s.contains(&jump), "цель прыжка {jump} в памяти");
            assert!(s.total_len() <= s.config().max_messages + 60);
            s.assert_invariants();
        }
        // Хвост всегда в памяти: новое сообщение дописывается без загрузки.
        let tail = s.tail().expect("хвост");
        assert!(!s.segment(tail).unwrap().is_empty());
    }

    /// Две панели одной беседы в разных местах: оба якоря живы, лимит соблюдён.
    #[test]
    fn two_panes_on_one_conversation_keep_both_regions() {
        let mut s = store();
        s.ingest(page(Origin::Latest, 600, 1000, true, false));
        s.evict(&[640, 900]);
        assert!(s.contains(&640) && s.contains(&900));
        assert!(s.total_len() <= s.config().max_messages);
    }

    // -- модельный тест -------------------------------------------------------------------

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
    }

    /// Случайные страницы, правки и выгрузки против «настоящей» плотной истории:
    /// каждый сегмент обязан быть непрерывным отрезком истории, границы — честными.
    #[test]
    fn random_operations_keep_every_segment_a_contiguous_slice_of_history() {
        for seed in 1..=40u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut s = store();
            let mut top: u32 = 1500; // история 0..top, top растёт при push_tail
            let mut pins: Vec<u32> = Vec::new();

            for _ in 0..400 {
                match rng.below(6) {
                    0 => {
                        let from = top.saturating_sub(60);
                        s.ingest(page(Origin::Latest, from, top, from > 0, false));
                    }
                    1 => {
                        let c = rng.below(u64::from(top)) as u32;
                        let from = c.saturating_sub(30);
                        let to = (c + 30).min(top);
                        s.ingest(page(Origin::Around(c), from, to, from > 0, to < top));
                    }
                    2 => {
                        if let Some(c) = pick_boundary(&s, &mut rng, true) {
                            let from = c.saturating_sub(60);
                            s.ingest(page(Origin::Before(c), from, c, from > 0, true));
                        }
                    }
                    3 => {
                        if let Some(c) = pick_boundary(&s, &mut rng, false) {
                            let to = (c + 1 + 60).min(top);
                            s.ingest(page(Origin::After(c), c + 1, to, true, to < top));
                        }
                    }
                    4 => {
                        // Новое сообщение. В хвосте — только если хвост «дотянут» до конца истории.
                        let reaches = s
                            .tail()
                            .and_then(|k| s.segment(k))
                            .and_then(|seg| seg.last_position())
                            .is_some_and(|p| p.id + 1 == top);
                        if reaches || s.tail().is_none() {
                            s.push_tail(top, i64::from(top), Arc::new(format!("m{top}")), Edge::Open);
                            top += 1;
                        }
                    }
                    _ => {
                        pins.clear();
                        for _ in 0..rng.below(3) {
                            if let Some(id) = pick_any(&s, &mut rng) {
                                pins.push(id);
                            }
                        }
                        let evicted = s.evict(&pins);
                        for id in &evicted {
                            assert!(!s.contains(id), "seed {seed}: выгруженное осталось");
                        }
                        for id in &pins {
                            if evicted.contains(id) {
                                panic!("seed {seed}: выгружен запиненный {id}");
                            }
                        }
                    }
                }
                s.assert_invariants();
                for (_, seg) in s.segments() {
                    // Плотная история: sequence подряд.
                    for w in seg.seqs.windows(2) {
                        assert_eq!(w[1], w[0] + 1, "seed {seed}: дырка внутри сегмента");
                    }
                    for (i, id) in seg.items().keys().enumerate() {
                        assert_eq!(i64::from(*id), seg.seqs[i], "seed {seed}: id и sequence разошлись");
                    }
                    if seg.older() == Edge::Closed {
                        assert_eq!(seg.seqs.first().copied(), Some(0), "seed {seed}: ложный край сверху");
                    }
                    if seg.newer() == Edge::Closed {
                        assert_eq!(
                            seg.seqs.last().copied(),
                            Some(i64::from(top) - 1),
                            "seed {seed}: ложный край снизу"
                        );
                    }
                }
            }
        }
    }

    fn pick_any(s: &Store, rng: &mut Rng) -> Option<u32> {
        let total = s.total_len() as u64;
        if total == 0 {
            return None;
        }
        let mut n = rng.below(total) as usize;
        for (_, seg) in s.segments() {
            if n < seg.len() {
                return seg.items().get_index(n).map(|(id, _)| *id);
            }
            n -= seg.len();
        }
        None
    }

    /// Первое (`first == true`) или последнее сообщение случайного сегмента.
    fn pick_boundary(s: &Store, rng: &mut Rng, first: bool) -> Option<u32> {
        let count = s.segment_count() as u64;
        if count == 0 {
            return None;
        }
        let (_, seg) = s.segments().nth(rng.below(count) as usize)?;
        let p = if first { seg.first_position() } else { seg.last_position() };
        p.map(|p| p.id)
    }
}
