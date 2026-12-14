//! Single L1 owner of current message revisions, pane views, and mock history.
//!
//! Payload mutation and its window/geometry/history effects stay inside one
//! exclusive store borrow. Frames retain immutable Arc snapshots of old revisions.

use std::sync::Arc;

use rustc_hash::FxHashMap;
use voxy_common::str::shared::SharedStr;

use crate::message_runtime::DeliveryEvent;
use crate::message_server::{ConversationId, HistoryRequest, MessageDto, SendMessage};
use lib_protocol::identifiers::{IdUuid, MessageId};

/// Состояние доставки собственного сообщения.
///
/// `Saving`/`Pending` — ещё не у сервера; `Accepted` — получено сервером (одна галочка);
/// `Delivered` — получено адресатом (две галочки); `Read` — прочитано адресатом (две закрашенные).
/// `Delivered`/`Read` выставляются только событиями от адресата, не локальной отправкой.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryState {
    Saving,
    Pending,
    Failed(SharedStr),
    Accepted,
    Delivered,
    Read,
}

/// Shared `Accepted` singleton returned by [`MessageViewStore::delivery_state`] for
/// messages confirmed through the master (own messages that were acked and removed from
/// `sends`).
const ACCEPTED: DeliveryState = DeliveryState::Accepted;

#[derive(Debug)]
struct LocalSend {
    message: Arc<ChatMessageItem>,
    canonical: Option<MessageId>,
    state: DeliveryState,
}

/// Принятое от источника сообщение, готовое для мастера.
struct Staged {
    id: MessageId,
    sequence: i64,
    message: Arc<ChatMessageItem>,
    /// Новая версия (иначе — прежний `Arc` резидентного сообщения).
    fresh: bool,
}

#[derive(Debug)]
struct RemoteRevision {
    sequence: i64,
    revision: i64,
    nonce: Option<MessageId>,
}

use crate::voxy_ui::data::message_view::{
    CachedViewLayout, MessageMaster, MessageView, ViewFrame, ViewReport,
};
use crate::voxy_ui::data::mock::{
    FAKE_HISTORY_MESSAGES, MOCK_FIRST_PAGE, MOCK_LATENCY_SECS, MOCK_OLDER_PAGE, MockHistory,
    SimpleRng, mock_message, mock_message_id,
};
use crate::voxy_ui::data::types::{ChatMessageItem, ConvKey, ViewKey};
use crate::voxy_ui::message_store::{Edge, Ingest, Origin, Page, Pushed, SegmentKey, StoreConfig};
use crate::voxy_ui::messages::WINDOW_SIZE;

/// Локальные (ещё не подтверждённые сервером) сообщения получают sequence выше любого
/// настоящего и растущий: они всегда в хвосте в порядке отправки.
const PENDING_SEQ_BASE: i64 = i64::MAX / 2;
/// Демо-история нумеруется от этого значения: `sequence = MOCK_SEQ_BASE + n`.
const MOCK_SEQ_BASE: i64 = 1;
/// За сколько сообщений до границы загруженного вью просит соседнюю страницу.
const PREFETCH_MARGIN: usize = 0;

/// Owns current conversation payloads and coordinates all dependent pane state.
#[derive(Debug, Default)]
pub struct MessageViewStore {
    masters: FxHashMap<ConvKey, MessageMaster>,
    message_views: FxHashMap<ViewKey, MessageView>,
    history: FxHashMap<ConvKey, MockHistory>,
    runtime: Option<crate::message_runtime::MessageRuntime>,
    remote: FxHashMap<ConvKey, RemoteHistory>,
    runtime_frame: Option<u64>,
    delivery_closed: bool,
    sends: FxHashMap<(ConvKey, MessageId), LocalSend>,
    revisions: FxHashMap<(ConvKey, MessageId), RemoteRevision>,
    /// Источник локальных ревизий: каждая версия сообщения получает уникальный номер
    /// (ключ кэшей раскладки текста; адрес `Arc` для этого не годится — `make_mut`
    /// правит на месте, а освобождённый адрес может быть переиспользован).
    rev_clock: u32,
    /// Следующий sequence для локальных сообщений (см. [`PENDING_SEQ_BASE`]).
    pending_seq: i64,
    /// Лимиты памяти на беседу (у демо-источника выгрузка выключена).
    cfg: StoreConfig,
    /// Сообщения, выгруженные из памяти и ещё не забранные кэшами текста.
    evicted: Vec<MessageId>,
    /// Растёт при любом изменении сообщений, доставки или видов бесед. По нему кэш панелей
    /// решает, что ленту надо перерисовать (см. `ThreadBehavior::dirty_rev`).
    data_rev: u64,
}

/// Выдать следующую локальную ревизию (0 зарезервирован за «не выдана»).
fn next_rev(clock: &mut u32) -> u32 {
    *clock = clock.wrapping_add(1).max(1);
    *clock
}

#[derive(Debug)]
struct RemoteHistory {
    identity: crate::message_server::ConversationId,
    started: bool,
    error: Option<SharedStr>,
}

impl MessageViewStore {
    /// Replace the in-memory demo source. Call before opening message panes.
    pub fn attach_runtime(
        &mut self,
        runtime: crate::message_runtime::MessageRuntime,
        conversations: impl IntoIterator<Item = (ConvKey, crate::message_server::ConversationId)>,
    ) {
        self.clear_views();
        self.masters.clear();
        self.cfg = StoreConfig::default();
        self.history.clear();
        self.sends.clear();
        self.revisions.clear();
        self.remote = conversations
            .into_iter()
            .map(|(key, identity)| {
                (
                    key,
                    RemoteHistory {
                        identity,
                        started: false,
                        error: None,
                    },
                )
            })
            .collect();
        self.runtime = Some(runtime);
        self.runtime_frame = None;
        self.delivery_closed = false;
    }

    /// Keep runtime ownership and acknowledged closure inside the store.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn shutdown_runtime(&mut self, sender: crossfire::oneshot::TxOneshot<Result<(), String>>) {
        let Some(runtime) = self.runtime.take() else {
            sender.send(Ok(()));
            return;
        };
        tokio::spawn(async move {
            let result = runtime.shutdown().await;
            sender.send(result);
        });
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn take_runtime(&mut self) -> Option<crate::message_runtime::MessageRuntime> {
        self.runtime.take()
    }

    pub fn register_remote(
        &mut self,
        conv: ConvKey,
        identity: crate::message_server::ConversationId,
    ) {
        if self.runtime.is_some() {
            self.remote.entry(conv).or_insert(RemoteHistory {
                identity,
                started: false,
                error: None,
            });
        }
    }

    /// Each queue gets four events per frame so delivery cannot starve history.
    pub fn tick_runtime(&mut self, frame: u64) {
        if self.runtime_frame == Some(frame) {
            return;
        }
        self.runtime_frame = Some(frame);
        let delivery_drained = self.poll_delivery();
        let mut drained = 0;
        for _ in 0..4 {
            let event = match self.runtime.as_mut().map(|r| r.try_recv()) {
                Some(Ok(Some(event))) => event,
                Some(Err(error)) => {
                    let error = SharedStr::from(error);
                    for state in self.remote.values_mut() {
                        state.error = Some(error.clone());
                    }
                    break;
                }
                _ => break,
            };
            drained += 1;
            let request = event.request;
            let Some((&conv, state)) = self
                .remote
                .iter_mut()
                .find(|(_, state)| state.identity == request.conversation())
            else {
                continue;
            };
            match event.result {
                Err(error) => state.error = Some(error.into()),
                Ok(page) => {
                    state.started = true;
                    state.error = None;
                    self.ingest_remote_page(conv, request, page);
                }
            }
        }
        // Producer completion wakes handle latency. Only a saturated drain budget
        // needs another frame: previously coalesced wakes may cover more pages.
        if (drained == 4 || delivery_drained == 4)
            && let Some(runtime) = &self.runtime
        {
            runtime.request_repaint();
        }
    }

    pub fn delivery_state(&self, conv: ConvKey, id: MessageId) -> Option<&DeliveryState> {
        self.sends
            .get(&(conv, id))
            .or_else(|| {
                self.sends.iter().find_map(|(&(key, _), send)| {
                    (key == conv && send.canonical == Some(id)).then_some(send)
                })
            })
            .map(|send| &send.state)
            .or_else(|| {
                self.masters
                    .get(&conv)
                    .and_then(|m| m.get(&id))
                    .is_some_and(|msg| msg.is_own)
                    .then_some(&ACCEPTED)
            })
    }

    pub fn retry_message(&mut self, conv: ConvKey, id: MessageId) {
        self.bump();
        let nonce = self.sends.iter().find_map(|(&(key, nonce), send)| {
            (key == conv
                && (nonce == id || send.canonical == Some(id))
                && matches!(send.state, DeliveryState::Failed(_)))
            .then_some(nonce)
        });
        if let Some(nonce) = nonce {
            self.submit_send(conv, nonce, true);
        }
    }

    fn submit_send(&mut self, conv: ConvKey, nonce: MessageId, retry: bool) {
        // Bound volatile in-flight submissions, not retained failed messages/drafts.
        let saturated = self
            .sends
            .iter()
            .filter(|(key, s)| **key != (conv, nonce) && s.state == DeliveryState::Saving)
            .count()
            >= 32;
        let Some(send) = self.sends.get_mut(&(conv, nonce)) else {
            return;
        };
        let result = if saturated {
            Err("Too many messages awaiting durable storage; retry this message".into())
        } else if let (Some(runtime), Some(remote)) = (&mut self.runtime, self.remote.get(&conv)) {
            // Runtime takes owned work; the Arc remains the immutable retry source.
            let request = SendMessage {
                conversation: remote.identity,
                nonce,
                message: (*send.message).clone(),
            };
            if retry {
                runtime.retry_message(request)
            } else {
                runtime.send_message(request)
            }
        } else {
            Err("Message runtime or conversation unavailable".into())
        };
        send.state = match result {
            Ok(()) => DeliveryState::Saving,
            Err(error) => DeliveryState::Failed(error.into()),
        };
        let id = send.canonical.unwrap_or(nonce);
        self.invalidate_delivery(conv, id);
    }

    fn invalidate_delivery(&mut self, conv: ConvKey, id: MessageId) {
        self.bump();
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.heights.invalidate(&id);
        }
    }

    fn poll_delivery(&mut self) -> usize {
        if self.delivery_closed {
            return 0;
        }
        let mut drained = 0;
        for _ in 0..4 {
            match self.runtime.as_mut().map(|r| r.try_recv_delivery()) {
                Some(Ok(Some(event))) => {
                    drained += 1;
                    self.apply_delivery(event);
                }
                Some(Err(error)) => {
                    self.delivery_closed = true;
                    let error = SharedStr::from(error);
                    for send in self.sends.values_mut().filter(|s| {
                        matches!(s.state, DeliveryState::Saving | DeliveryState::Pending)
                    }) {
                        send.state = DeliveryState::Failed(error.clone());
                    }
                    for view in self.message_views.values_mut() {
                        for (&id, _) in self
                            .masters
                            .get(&view.conv)
                            .into_iter()
                            .flat_map(|m| m.iter())
                        {
                            view.heights.invalidate(&id);
                        }
                    }
                    break;
                }
                _ => break,
            }
        }
        drained
    }

    fn apply_delivery(&mut self, event: DeliveryEvent) {
        self.bump();
        if let DeliveryEvent::Restored(pending) = event {
            for pending in pending {
                let request = pending.request;
                let Some(conv) = self.conversation_key(request.conversation) else {
                    continue;
                };
                if self.sends.contains_key(&(conv, request.nonce)) {
                    continue;
                }
                let mut message = request.message;
                message.id = request.nonce;
                message.rev = next_rev(&mut self.rev_clock);
                let message = Arc::new(message);
                let canonical = self.revisions.iter().find_map(|(&(key, id), revision)| {
                    (key == conv && revision.nonce == Some(request.nonce)).then_some(id)
                });
                if canonical.is_none() {
                    let sequence = self.next_pending_seq();
                    let cfg = self.cfg;
                    self.masters
                        .entry(conv)
                        .or_insert_with(|| MessageMaster::new(cfg))
                        .push_tail(request.nonce, sequence, Arc::clone(&message), Edge::Open);
                }
                self.sends.insert(
                    (conv, request.nonce),
                    LocalSend {
                        message,
                        canonical,
                        state: pending
                            .error
                            .map_or(DeliveryState::Pending, |e| DeliveryState::Failed(e.into())),
                    },
                );
                self.invalidate_views(conv);
            }
            return;
        }
        let (conversation, nonce) = match &event {
            DeliveryEvent::Persisted {
                conversation,
                nonce,
            }
            | DeliveryEvent::Failed {
                conversation,
                nonce,
                ..
            } => (*conversation, *nonce),
            DeliveryEvent::Accepted(ack) => (ack.conversation, ack.nonce),
            DeliveryEvent::Restored(_) => return,
        };
        let Some(conv) = self.conversation_key(conversation) else {
            return;
        };
        match event {
            DeliveryEvent::Accepted(ack) => {
                let id = ack.message.message.id;
                self.merge_remote(conv, ack.message);
                self.sends.remove(&(conv, nonce));
                self.invalidate_delivery(conv, id);
                self.invalidate_views(conv);
            }
            DeliveryEvent::Persisted { .. } | DeliveryEvent::Failed { .. } => {
                if let Some(send) = self.sends.get_mut(&(conv, nonce))
                    && send.state != DeliveryState::Accepted
                {
                    send.state = match event {
                        DeliveryEvent::Failed { error, .. } => DeliveryState::Failed(error.into()),
                        _ => DeliveryState::Pending,
                    };
                    let id = send.canonical.unwrap_or(nonce);
                    self.invalidate_delivery(conv, id);
                }
            }
            DeliveryEvent::Restored(_) => {}
        }
    }

    fn conversation_key(&self, identity: ConversationId) -> Option<ConvKey> {
        self.remote
            .iter()
            .find_map(|(&key, remote)| (remote.identity == identity).then_some(key))
    }

    /// Принять сообщение от источника: подмена nonce, проверка ревизии, локальная ревизия.
    ///
    /// Резидентное сообщение с той же или более новой ревизией не меняется, но возвращается
    /// (с прежним `Arc`): страница обязана целиком попасть в `ingest`, иначе соседние
    /// сегменты не склеятся. `None` — только если принимать нечего.
    fn stage_remote(&mut self, conv: ConvKey, dto: MessageDto) -> Option<Staged> {
        self.bump();
        let id = dto.message.id;
        if let Some(nonce) = dto.nonce {
            let old = self.sends.get_mut(&(conv, nonce)).map(|send| {
                let old = send.canonical.unwrap_or(nonce);
                send.canonical = Some(id);
                old
            });
            if let Some(old) = old.filter(|old| *old != id) {
                if let Some(master) = self.masters.get_mut(&conv) {
                    master.remove(&old);
                }
                self.remap_message(conv, old, id);
            }
        }
        let resident = self.masters.get(&conv).and_then(|m| m.get(&id)).cloned();
        let current = self
            .revisions
            .get(&(conv, id))
            .is_some_and(|r| r.revision >= dto.revision);
        if current && let Some(existing) = resident {
            return Some(Staged {
                id,
                sequence: dto.sequence,
                message: existing,
                fresh: false,
            });
        }
        self.revisions.insert(
            (conv, id),
            RemoteRevision {
                sequence: dto.sequence,
                revision: dto.revision,
                nonce: dto.nonce,
            },
        );
        let mut message = dto.message;
        message.rev = next_rev(&mut self.rev_clock);
        self.invalidate_delivery(conv, id);
        Some(Staged {
            id,
            sequence: dto.sequence,
            message: Arc::new(message),
            fresh: true,
        })
    }

    /// Одно подтверждённое сообщение (ack отправки): в хвост беседы по своему sequence.
    fn merge_remote(&mut self, conv: ConvKey, dto: MessageDto) {
        self.bump();
        let Some(staged) = self.stage_remote(conv, dto) else {
            return;
        };
        if !staged.fresh {
            return;
        }
        let cfg = self.cfg;
        self.masters
            .entry(conv)
            .or_insert_with(|| MessageMaster::new(cfg))
            .push_tail(staged.id, staged.sequence, staged.message, Edge::Open);
        self.invalidate_views(conv);
    }

    /// Страница истории от рантайма: в мастер с учётом направления запроса.
    fn ingest_remote_page(
        &mut self,
        conv: ConvKey,
        request: HistoryRequest,
        page: crate::message_server::Page,
    ) {
        self.bump();
        let origin = match request {
            HistoryRequest::Before(before) => match before.cursor {
                Some(cursor) => Origin::Before(cursor.id),
                None => Origin::Latest,
            },
            HistoryRequest::After(after) => Origin::After(after.cursor.id),
        };
        let (has_older, has_newer) = (page.has_older, page.has_newer);
        let items: Vec<_> = page
            .messages
            .into_iter()
            .filter_map(|dto| self.stage_remote(conv, dto))
            .map(|staged| (staged.id, staged.sequence, staged.message))
            .collect();
        let cfg = self.cfg;
        let outcome = self
            .masters
            .entry(conv)
            .or_insert_with(|| MessageMaster::new(cfg))
            .ingest(Page {
                origin,
                items,
                has_older,
                has_newer,
            });
        if outcome != Ingest::Stale {
            self.invalidate_views(conv);
        }
    }

    fn invalidate_views(&mut self, conv: ConvKey) {
        self.bump();
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.invalidate();
        }
    }

    fn remap_message(&mut self, conv: ConvKey, old: MessageId, id: MessageId) {
        self.bump();
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            if view.anchor == Some(old) {
                view.anchor = Some(id);
            }
            if let Some((anchor, _)) = &mut view.anchor_model_y
                && *anchor == old
            {
                *anchor = id;
            }
            for (position, _, _) in &mut view.positions {
                if *position == old {
                    *position = id;
                }
            }
            // Seed the private scroll tracker through its normal frame interface.
            if let (Some(anchor), Some(offset)) = (view.anchor, view.offset_eff)
                && let Some(&(_, top, bottom)) = view.positions.iter().find(|p| p.0 == anchor)
            {
                view.tracker
                    .end_frame(&[(anchor, top, bottom)], offset, false, 0.0);
            }
            view.heights.invalidate(&old);
            view.heights.invalidate(&id);
            view.view.invalidate();
        }
    }

    pub fn runtime_error(&self, conv: ConvKey) -> Option<&str> {
        self.remote
            .get(&conv)
            .and_then(|state| state.error.as_deref())
    }

    pub fn retry_history(&mut self, conv: ConvKey) {
        self.bump();
        if let Some(state) = self.remote.get_mut(&conv) {
            state.error = None;
        }
        self.request_remote(conv);
    }

    /// Первая («последняя») страница беседы.
    fn request_remote(&mut self, conv: ConvKey) {
        self.submit_history(conv, |identity| {
            crate::message_server::Before {
                conversation: identity,
                cursor: None,
            }
            .into()
        });
    }

    fn submit_history(
        &mut self,
        conv: ConvKey,
        build: impl FnOnce(ConversationId) -> HistoryRequest,
    ) {
        let (Some(runtime), Some(state)) = (self.runtime.as_mut(), self.remote.get_mut(&conv))
        else {
            return;
        };
        if state.error.is_some() {
            return;
        }
        if let Err(error) = runtime.request(build(state.identity)) {
            state.error = Some(error.into());
        }
    }

    fn next_pending_seq(&mut self) -> i64 {
        self.pending_seq += 1;
        PENDING_SEQ_BASE + self.pending_seq
    }

    pub fn with_mock_history(history: FxHashMap<ConvKey, MockHistory>) -> Self {
        Self {
            history,
            cfg: StoreConfig::unbounded(),
            ..Self::default()
        }
    }

    #[inline]
    fn bump(&mut self) {
        self.data_rev = self.data_rev.wrapping_add(1);
    }

    /// Ревизия данных: меняется при любом изменении сообщений, доставки и видов.
    pub fn data_rev(&self) -> u64 {
        self.data_rev
    }

    /// Продлить жизнь видам беседы: панель, воспроизведённая из кэша, не вызывает
    /// `begin_message_view`, а виды, не отмеченные в прошлом кадре, выгружаются.
    pub fn keep_views_alive(&mut self, conv: ConvKey) {
        let Some(frame) = self.runtime_frame else {
            return;
        };
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.last_frame = frame;
        }
    }

    pub fn master_ref(&self, conv: ConvKey) -> Option<&MessageMaster> {
        self.masters.get(&conv)
    }

    pub fn clear_views(&mut self) {
        self.bump();
        self.message_views.clear();
    }

    #[cfg(test)]
    pub fn has_view(&self, key: ViewKey) -> bool {
        self.message_views.contains_key(&key)
    }

    /// Register a newly created conversation without replacing existing revisions.
    pub fn ensure_conversation(&mut self, conv: ConvKey, initial: Option<ChatMessageItem>) {
        if self.masters.contains_key(&conv) {
            return;
        }
        let mut master = MessageMaster::new(self.cfg);
        let initial = if self.runtime.is_some() {
            None
        } else {
            initial
        };
        if let Some(mut message) = initial {
            message.rev = next_rev(&mut self.rev_clock);
            let sequence = self.next_pending_seq();
            master.push_tail(message.id, sequence, Arc::new(message), Edge::Closed);
            if let Some(history) = self.history.get_mut(&conv) {
                history.seeded = true;
                history.remaining = 0;
                history.ready_at = None;
            }
        }
        self.masters.insert(conv, master);
        self.invalidate_views(conv);
    }

    pub fn begin_message_view(
        &mut self,
        key: ViewKey,
        frame: u64,
        now: f64,
        width: f32,
    ) -> ViewFrame {
        voxy_common::alloc_scope!("dm::begin_view");
        let conv = key.0;
        {
            self.tick_runtime(frame);
            if self.runtime.is_some() && self.remote.get(&conv).is_some_and(|s| !s.started) {
                self.request_remote(conv);
            }
        }
        self.poll_history(now);
        self.prune_message_views(frame);
        self.seed_mock_history(conv);

        let loading_older = self
            .history
            .get(&conv)
            .is_some_and(|h| h.ready_at.is_some());
        let loading_older = loading_older
            || self.remote.get(&conv).is_some_and(|state| {
                self.runtime
                    .as_ref()
                    .is_some_and(|r| r.is_pending(state.identity))
            });
        let empty = MessageMaster::default();
        let none = indexmap::IndexMap::new();
        let master = self.masters.get(&conv).unwrap_or(&empty);
        let total = master.total_len();

        let view = self
            .message_views
            .entry(key)
            .or_insert_with(|| MessageView::new(conv));
        view.last_frame = frame;
        view.heights.set_width(width);

        let segment = view_segment(master, view.anchor);
        let stamp = segment.map(|(k, s)| (k, s.epoch()));
        if view.seg != stamp {
            // Сегмент другой или в нём сдвинулись индексы: окна строятся заново.
            view.view.invalidate();
            view.seg = stamp;
        }
        let items = segment.map_or(&none, |(_, s)| s.items());
        let len = items.len();
        let anchor_idx = view
            .anchor
            .and_then(|id| items.get_index_of(&id))
            .unwrap_or(len.saturating_sub(1));
        view.view.sync(items, anchor_idx);
        let span = view.view.span().unwrap_or((len, len));

        let mut out = ViewFrame {
            windows: view.view.windows().clone(),
            above_px: 0.0,
            below_px: 0.0,
            scroll_to: None,
            is_empty: total == 0,
            loading_older,
            positions: std::mem::take(&mut view.positions),
            content_width: view.content_width,
            residual_scroll: view.scroll_to.take(),
        };
        let wants = segment
            .filter(|_| total > 0)
            .map(|(k, _)| master.wants(k, span.0, span.1, PREFETCH_MARGIN));
        self.layout_message_view(key, &mut out);

        if let Some(wants) = wants {
            if wants.older.is_some() {
                self.request_older(conv, now, wants.older);
            }
            if let Some(newer) = wants.newer {
                self.request_newer(conv, newer);
            }
        }
        self.evict_if_needed(conv);
        out
    }

    /// Измеренная высота строки сообщения во вью (вместе с интервалом после неё).
    pub fn known_height(&self, key: ViewKey, id: MessageId) -> Option<f32> {
        self.message_views
            .get(&key)
            .and_then(|v| v.heights.known_height(&id))
    }

    pub fn is_height_known(&self, key: ViewKey, id: MessageId) -> bool {
        self.message_views
            .get(&key)
            .is_some_and(|v| v.heights.is_known(&id))
    }

    pub fn record_heights(&mut self, key: ViewKey, heights: &[(MessageId, f32)]) {
        if let Some(view) = self.message_views.get_mut(&key) {
            for &(id, h) in heights {
                view.heights.record(id, h);
            }
            view.cached_layout = None;
        }
    }

    pub fn refresh_message_view(&mut self, key: ViewKey, frame: &mut ViewFrame) {
        voxy_common::alloc_scope!("dm::refresh_view");
        self.layout_message_view(key, frame);
    }

    fn layout_message_view(&mut self, key: ViewKey, frame: &mut ViewFrame) {
        let conv = key.0;
        let empty = MessageMaster::default();
        let none = indexmap::IndexMap::new();
        let master = self.masters.get(&conv).unwrap_or(&empty);
        let Some(view) = self.message_views.get_mut(&key) else {
            return;
        };
        let segment = view.seg.and_then(|(k, _)| master.segment(k));
        let items = segment.map_or(&none, |s| s.items());
        let len = items.len();
        let (older, newer) =
            segment.map_or((Edge::Closed, Edge::Closed), |s| (s.older(), s.newer()));

        let (span_start, span_end) = view.view.span().unwrap_or((len, len));
        let cached = view.cached_layout.take();
        let hit = cached.as_ref().is_some_and(|c| {
            c.seg == view.seg
                && c.width_bits == view.content_width.to_bits()
                && c.span == (span_start, span_end)
                && c.anchor_model_y == view.anchor_model_y
                && c.offset_eff_bits == view.offset_eff.map(f32::to_bits)
                && c.residual_scroll_bits == frame.residual_scroll.map(f32::to_bits)
        });
        if hit {
            let c = cached.unwrap();
            view.fake_above_px = c.fake_above_px;
            view.fake_below_px = c.fake_below_px;
            view.applied_shift = c.applied_shift;
            view.cached_layout = Some(c.clone());
            frame.above_px = c.above_px;
            frame.below_px = c.below_px;
            frame.scroll_to = c.scroll_to;
            return;
        }

        let fake = FAKE_HISTORY_MESSAGES * view.heights.avg();
        view.fake_above_px = if older == Edge::Open { fake } else { 0.0 };
        view.fake_below_px = if newer == Edge::Open { fake } else { 0.0 };

        frame.scroll_to = frame.residual_scroll;
        view.applied_shift = 0.0;
        if let (Some((anchor_id, prev_model)), Some(offset)) =
            (view.anchor_model_y, view.offset_eff)
            && let Some(idx) = items.get_index_of(&anchor_id)
        {
            let model_now = view.fake_above_px + view.heights.range_height(items, 0, idx);
            let delta = model_now - prev_model;
            if delta.abs() > 0.5 {
                view.applied_shift = delta;
                frame.scroll_to = Some((offset + delta).max(0.0));
            }
        }

        frame.above_px = view.fake_above_px + view.heights.range_height(items, 0, span_start);
        frame.below_px = view.heights.range_height(items, span_end, len) + view.fake_below_px;
        view.cached_layout = Some(CachedViewLayout {
            seg: view.seg,
            width_bits: view.content_width.to_bits(),
            span: (span_start, span_end),
            anchor_model_y: view.anchor_model_y,
            offset_eff_bits: view.offset_eff.map(f32::to_bits),
            residual_scroll_bits: frame.residual_scroll.map(f32::to_bits),
            fake_above_px: view.fake_above_px,
            fake_below_px: view.fake_below_px,
            applied_shift: view.applied_shift,
            above_px: frame.above_px,
            below_px: frame.below_px,
            scroll_to: frame.scroll_to,
        });
    }

    pub fn end_message_view(&mut self, key: ViewKey, report: ViewReport) -> bool {
        voxy_common::alloc_scope!("dm::end_view");
        let ViewReport {
            mut positions,
            offset,
            viewport_h,
            content_h,
            content_w,
        } = report;
        let master = self.masters.get(&key.0);
        let Some(view) = self.message_views.get_mut(&key) else {
            return false;
        };
        // Пока ниже загруженного есть ещё сообщения, «низ» ленты — не настоящий низ беседы.
        let at_bottom = view.fake_below_px == 0.0 && offset + viewport_h >= content_h - 1.0;
        let mut heights_changed = false;
        for &(id, top, bottom) in &positions {
            let h = bottom - top;
            if let Some(old) = view.heights.known_height(&id)
                && (old - h).abs() > 0.5
            {
                // Источник рывков: высота уже измеренного сообщения изменилась между кадрами.
                // Включить: RUST_LOG=voxy::feed_height=debug.
                tracing::debug!(target: "voxy::feed_height", ?id, old, new = h, "height changed");
            }
            if !view.heights.is_known(&id)
                || (view.heights.known_height(&id).unwrap_or(h) - h).abs() > 0.01
            {
                view.heights.record(id, h);
                heights_changed = true;
            }
        }
        let content_width_changed = (content_w - view.content_width).abs() > 0.01;
        if heights_changed || content_width_changed {
            view.cached_layout = None;
        }
        let outcome = view
            .tracker
            .end_frame(&positions, offset, at_bottom, view.applied_shift);
        let mut scroll_to = outcome.scroll_to;
        if view.fake_above_px > 0.0 && scroll_to.unwrap_or(offset) < view.fake_above_px - 0.5 {
            scroll_to = Some(view.fake_above_px);
        }
        if view.fake_below_px > 0.0 {
            // Нельзя уехать в зазор под загруженным: сначала догрузится следующая страница.
            let max_offset = (content_h - viewport_h - view.fake_below_px).max(0.0);
            if scroll_to.unwrap_or(offset) > max_offset + 0.5 {
                scroll_to = Some(max_offset);
            }
        }
        view.scroll_to = scroll_to;
        view.content_width = content_w;
        let eff_offset = scroll_to.unwrap_or(offset);
        view.offset_eff = Some(eff_offset);

        let items = view
            .seg
            .and_then(|(k, _)| master.and_then(|m| m.segment(k)))
            .map(|s| s.items());

        // Если ни одно сообщение из текущих 3 окон не попало в видимую область
        // [eff_offset, eff_offset + viewport_h] (резкий прыжок скроллбаром в пустой спейсер),
        // сразу перенацеливаем якорь по `eff_offset` во всём загруженном сегменте.
        let any_window_visible = positions
            .iter()
            .any(|&(_, top, bottom)| bottom >= eff_offset && top <= eff_offset + viewport_h);
        let mut jumped_window = false;
        let resolved_anchor = if !any_window_visible && let Some(items) = items {
            let local_y = (eff_offset + viewport_h * 0.5 - view.fake_above_px).max(0.0);
            item_index_at_y(items, &view.heights, local_y)
                .and_then(|idx| items.get_index(idx).map(|(&id, _)| id))
                .inspect(|_| {
                    view.view.invalidate();
                    view.cached_layout = None;
                    jumped_window = true;
                })
                .or(outcome.anchor)
        } else {
            outcome.anchor
        };

        view.anchor = resolved_anchor;
        view.anchor_model_y = match (resolved_anchor, items) {
            (Some(id), Some(items)) if !at_bottom => items.get_index_of(&id).map(|idx| {
                (
                    id,
                    view.fake_above_px + view.heights.range_height(items, 0, idx),
                )
            }),
            _ => None,
        };
        positions.clear();
        view.positions = positions;
        scroll_to.is_some() || jumped_window
    }

    pub fn push_message(
        &mut self,
        conv: ConvKey,
        build: impl FnOnce(MessageId) -> ChatMessageItem,
    ) -> Option<MessageId> {
        self.bump();
        let sequence = self.next_pending_seq();
        let cfg = self.cfg;
        let runtime = self.runtime.is_some();
        let master = self
            .masters
            .entry(conv)
            .or_insert_with(|| MessageMaster::new(cfg));
        let id = if runtime {
            MessageId::new_v4()
        } else {
            crate::voxy_ui::data::mock::next_message_id(master)
        };
        let mut message = build(id);
        message.id = id;
        message.rev = next_rev(&mut self.rev_clock);
        let message = Arc::new(message);
        // Демо без загруженной истории не имеет «старее»; у рантайма история может быть.
        let older_if_new = if runtime { Edge::Open } else { Edge::Closed };
        let pushed = master.push_tail(id, sequence, Arc::clone(&message), older_if_new);
        if runtime {
            self.sends.insert(
                (conv, id),
                LocalSend {
                    message,
                    canonical: None,
                    state: DeliveryState::Saving,
                },
            );
        }
        if let Some(history) = self.history.get_mut(&conv)
            && !history.seeded
        {
            history.seeded = true;
            history.remaining = 0;
            history.ready_at = None;
        }
        if let (Pushed::Appended { key: seg_key, idx }, Some(master)) =
            (pushed, self.masters.get(&conv))
            && let Some(segment) = master.segment(seg_key)
        {
            for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
                match view.seg {
                    Some((key, _)) if key == seg_key => view.view.on_append(segment.items(), idx),
                    _ => view.view.invalidate(),
                }
            }
        } else {
            self.invalidate_views(conv);
        }
        if runtime {
            self.submit_send(conv, id, false);
        }
        Some(id)
    }

    pub fn update_message(
        &mut self,
        conv: ConvKey,
        id: MessageId,
        edit: impl FnOnce(&mut ChatMessageItem),
    ) -> bool {
        self.bump();
        let Some(master) = self.masters.get_mut(&conv) else {
            return false;
        };
        let Some((seg_key, idx)) = master.locate(&id) else {
            return false;
        };
        let Some(slot) = master.get_mut(&id) else {
            return false;
        };
        // COW retains immutable frames while publishing one current revision to every pane.
        let message = Arc::make_mut(slot);
        edit(message);
        // Editing content cannot change the identity used by the master and height cache.
        message.id = id;
        message.rev = next_rev(&mut self.rev_clock);
        let updated = Arc::clone(slot);
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.heights.invalidate(&id);
            if view.seg.is_some_and(|(key, _)| key == seg_key) {
                view.view.on_update(idx, &updated);
            }
        }
        true
    }

    pub fn message_count(&self, conv: ConvKey) -> usize {
        self.masters.get(&conv).map_or(0, |m| m.total_len())
    }

    pub fn has_older_messages(&self, conv: ConvKey) -> bool {
        if self.runtime.is_some() {
            // До первой страницы история заведомо есть; потом — по границам сегментов.
            return self.remote.get(&conv).is_some_and(|s| !s.started)
                || self
                    .masters
                    .get(&conv)
                    .is_some_and(|m| m.segments().any(|(_, s)| s.older() == Edge::Open));
        }
        self.history.get(&conv).is_some_and(|h| h.remaining > 0)
    }

    pub fn history_pending(&self) -> bool {
        if let Some(runtime) = &self.runtime {
            return self.remote.values().any(|s| runtime.is_pending(s.identity));
        }
        self.history.values().any(|h| h.ready_at.is_some())
    }

    fn prune_message_views(&mut self, frame: u64) {
        self.message_views
            .retain(|_, v| v.last_frame.saturating_add(1) >= frame);
    }

    fn request_older(
        &mut self,
        conv: ConvKey,
        now: f64,
        cursor: Option<crate::voxy_ui::message_store::Position<MessageId>>,
    ) {
        if self.runtime.is_some() {
            // Локальные сообщения не имеют настоящего sequence — от них листать нельзя.
            if let Some(pos) = cursor.filter(|p| p.sequence < PENDING_SEQ_BASE) {
                self.submit_history(conv, |identity| {
                    crate::message_server::Before {
                        conversation: identity,
                        cursor: Some(crate::message_server::Cursor {
                            sequence: pos.sequence,
                            id: pos.id,
                        }),
                    }
                    .into()
                });
            }
            return;
        }
        if let Some(h) = self.history.get_mut(&conv)
            && h.seeded
            && h.remaining > 0
            && h.ready_at.is_none()
        {
            h.ready_at = Some(now + MOCK_LATENCY_SECS);
        }
    }

    fn request_newer(
        &mut self,
        conv: ConvKey,
        pos: crate::voxy_ui::message_store::Position<MessageId>,
    ) {
        if self.runtime.is_none() || pos.sequence >= PENDING_SEQ_BASE {
            return;
        }
        self.submit_history(conv, |identity| {
            crate::message_server::After {
                conversation: identity,
                cursor: crate::message_server::Cursor {
                    sequence: pos.sequence,
                    id: pos.id,
                },
            }
            .into()
        });
    }

    /// Выгрузить из памяти всё, что далеко от якорей панелей и от хвоста беседы.
    fn evict_if_needed(&mut self, conv: ConvKey) {
        let Some(master) = self.masters.get_mut(&conv) else {
            return;
        };
        if !master.needs_eviction() {
            return;
        }
        let mut pins: Vec<MessageId> = self
            .message_views
            .values()
            .filter(|v| v.conv == conv)
            .filter_map(|v| v.anchor)
            .collect();
        // Неподтверждённые отправки — единственный источник для повтора: не выгружаем.
        pins.extend(
            self.sends
                .iter()
                .filter(|((c, _), s)| *c == conv && s.state != DeliveryState::Accepted)
                .map(|((_, nonce), s)| s.canonical.unwrap_or(*nonce)),
        );
        let gone = master.evict(&pins);
        if gone.is_empty() {
            return;
        }
        for id in &gone {
            self.revisions.remove(&(conv, *id));
        }
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            for id in &gone {
                view.heights.invalidate(id);
            }
            view.view.invalidate();
        }
        self.evicted.extend(gone);
    }

    /// Забрать id выгруженных сообщений (чтобы чистить кэши раскладки текста).
    pub fn drain_evicted(&mut self) -> Vec<MessageId> {
        std::mem::take(&mut self.evicted)
    }

    fn poll_history(&mut self, now: f64) {
        let ready: Vec<ConvKey> = self
            .history
            .iter()
            .filter(|(_, h)| h.ready_at.is_some_and(|t| t <= now))
            .map(|(k, _)| *k)
            .collect();
        for conv in ready {
            self.load_older_page(conv);
            self.bump();
        }
    }

    fn seed_mock_history(&mut self, conv: ConvKey) {
        let Some(h) = self.history.get_mut(&conv) else {
            return;
        };
        if h.seeded {
            return;
        }
        h.seeded = true;
        let cfg = self.cfg;
        let master = self
            .masters
            .entry(conv)
            .or_insert_with(|| MessageMaster::new(cfg));
        if !master.is_empty() {
            h.remaining = 0;
            return;
        }
        let page = MOCK_FIRST_PAGE.min(h.remaining);
        h.remaining -= page;
        let is_channel = matches!(conv, ConvKey::Channel { .. });
        let mut rng = SimpleRng::new();
        let mut items = Vec::with_capacity(page);
        for n in h.remaining..h.remaining + page {
            let id = mock_message_id(n);
            let mut message = mock_message(&mut rng, id, is_channel);
            message.rev = next_rev(&mut self.rev_clock);
            items.push((id, MOCK_SEQ_BASE + n as i64, Arc::new(message)));
        }
        master.ingest(Page {
            origin: Origin::Latest,
            items,
            has_older: h.remaining > 0,
            has_newer: false,
        });
    }

    fn load_older_page(&mut self, conv: ConvKey) {
        let Some(h) = self.history.get_mut(&conv) else {
            return;
        };
        h.ready_at = None;
        let page = MOCK_OLDER_PAGE.min(h.remaining);
        if page == 0 {
            return;
        }
        let cfg = self.cfg;
        let master = self
            .masters
            .entry(conv)
            .or_insert_with(|| MessageMaster::new(cfg));
        // Старейшее демо-сообщение — граница, от которой листаем вверх.
        let Some(first) = master
            .tail()
            .and_then(|k| master.segment(k))
            .and_then(|s| s.first_position())
        else {
            return;
        };
        h.remaining -= page;
        let is_channel = matches!(conv, ConvKey::Channel { .. });
        let mut rng = SimpleRng::new();
        let mut items = Vec::with_capacity(page);
        for n in h.remaining..h.remaining + page {
            let id = mock_message_id(n);
            let mut message = mock_message(&mut rng, id, is_channel);
            message.rev = next_rev(&mut self.rev_clock);
            items.push((id, MOCK_SEQ_BASE + n as i64, Arc::new(message)));
        }
        master.ingest(Page {
            origin: Origin::Before(first.id),
            items,
            has_older: h.remaining > 0,
            has_newer: true,
        });
        self.invalidate_views(conv);
    }
}

fn item_index_at_y(
    items: &indexmap::IndexMap<MessageId, Arc<ChatMessageItem>>,
    heights: &crate::voxy_ui::messages::HeightCache<MessageId>,
    local_y: f32,
) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let target = local_y.max(0.0);
    let mut acc = 0.0;
    for (idx, (id, _)) in items.iter().enumerate() {
        let h = heights.known_height(id).unwrap_or_else(|| heights.avg());
        if acc + h >= target {
            return Some(idx);
        }
        acc += h;
    }
    Some(items.len() - 1)
}

/// Сегмент, в котором вью рисует ленту: с её якорем, иначе хвост беседы, иначе любой.
fn view_segment(
    master: &MessageMaster,
    anchor: Option<MessageId>,
) -> Option<(
    SegmentKey,
    &crate::voxy_ui::message_store::Segment<MessageId, ChatMessageItem>,
)> {
    let key = anchor
        .and_then(|id| master.segment_of(&id))
        .or_else(|| master.tail())
        .or_else(|| master.segments().last().map(|(k, _)| k))?;
    master.segment(key).map(|s| (key, s))
}

#[cfg(test)]
mod delivery_tests {
    use super::*;
    use crate::message_server::{PAYLOAD_VERSION, PendingMessage, SendAck};

    const CONV: ConvKey = ConvKey::Chat(1);
    const IDENTITY: ConversationId = ConversationId::Chat(1);

    fn store() -> MessageViewStore {
        let mut store = MessageViewStore::default();
        store.remote.insert(
            CONV,
            RemoteHistory {
                identity: IDENTITY,
                started: true,
                error: None,
            },
        );
        // История загружена и пуста: старее ничего нет.
        store.masters.insert(CONV, MessageMaster::new(store.cfg));
        store.masters.get_mut(&CONV).unwrap().ingest(Page {
            origin: Origin::Latest,
            items: Vec::new(),
            has_older: false,
            has_newer: false,
        });
        store
    }

    fn request() -> SendMessage {
        let nonce = MessageId::new_v4();
        SendMessage {
            conversation: IDENTITY,
            nonce,
            message: ChatMessageItem {
                id: nonce,
                author: "You".into(),
                is_own: true,
                text: "retained draft".into(),
                timestamp: "Now".into(),
                attachment: None,
                reactions: Vec::new(),
                rev: 0,
            },
        }
    }

    fn canonical(request: &SendMessage, sequence: i64) -> MessageDto {
        // Tests keep the original request to verify stable retry identity.
        let mut message = request.message.clone();
        message.id = MessageId::new_v4();
        MessageDto {
            nonce: Some(request.nonce),
            version: PAYLOAD_VERSION,
            sequence,
            revision: 1,
            message,
        }
    }

    #[test]
    fn restored_pending_messages_share_records_in_independent_views() {
        let mut store = store();
        let request = request();
        let nonce = request.nonce;
        store.apply_delivery(DeliveryEvent::Restored(vec![PendingMessage {
            request,
            error: Some("offline".into()),
        }]));
        assert_eq!(store.message_count(CONV), 1);
        assert!(matches!(
            store.delivery_state(CONV, nonce),
            Some(DeliveryState::Failed(_))
        ));
        let original = Arc::clone(store.master_ref(CONV).unwrap().get(&nonce).unwrap());
        for pane in 0..10 {
            let frame = store.begin_message_view((CONV, pane), 1, 0.0, 400.0 + pane as f32);
            assert!(Arc::ptr_eq(&original, frame.messages().next().unwrap()));
            store.record_heights((CONV, pane), &[(nonce, 90.0 + pane as f32)]);
        }
        store
            .message_views
            .get_mut(&(CONV, 0))
            .unwrap()
            .heights
            .invalidate(&nonce);
        assert!(!store.is_height_known((CONV, 0), nonce));
        assert!(store.is_height_known((CONV, 1), nonce));
    }

    #[test]
    fn history_before_ack_promotes_once_without_losing_ten_pane_anchors() {
        let mut store = store();
        let request = request();
        let nonce = request.nonce;
        let dto = canonical(&request, 20);
        let id = dto.message.id;
        store.apply_delivery(DeliveryEvent::Restored(vec![PendingMessage {
            request,
            error: None,
        }]));
        for pane in 0..10 {
            store.begin_message_view((CONV, pane), 1, 0.0, 400.0);
            store.end_message_view(
                (CONV, pane),
                ViewReport {
                    positions: vec![(nonce, 40.0, 140.0)],
                    offset: 50.0,
                    viewport_h: 100.0,
                    content_h: 1000.0,
                    content_w: 400.0,
                },
            );
        }
        // A history page can race ahead of the durable client promotion event.
        store.merge_remote(CONV, dto.clone());
        store.invalidate_views(CONV);
        assert_eq!(store.message_count(CONV), 1);
        assert!(!store.master_ref(CONV).unwrap().contains_key(&nonce));
        assert_eq!(
            store.delivery_state(CONV, id),
            Some(&DeliveryState::Pending)
        );
        for pane in 0..10 {
            let view = &store.message_views[&(CONV, pane)];
            assert_eq!(view.anchor, Some(id));
            assert_eq!(view.offset_eff, Some(50.0));
            assert_eq!(view.anchor_model_y.map(|(id, _)| id), Some(id));
        }
        let ack = SendAck {
            conversation: IDENTITY,
            nonce,
            message: dto,
        };
        store.apply_delivery(DeliveryEvent::Accepted(ack.clone()));
        store.apply_delivery(DeliveryEvent::Accepted(ack));
        assert_eq!(store.message_count(CONV), 1);
        assert_eq!(
            store.delivery_state(CONV, id),
            Some(&DeliveryState::Accepted)
        );
        let current = Arc::clone(store.master_ref(CONV).unwrap().get(&id).unwrap());
        for pane in 0..10 {
            let frame = store.begin_message_view((CONV, pane), 2, 0.0, 400.0);
            assert!(Arc::ptr_eq(&current, frame.messages().next().unwrap()));
        }
    }

    #[test]
    fn late_history_cannot_overwrite_accepted_revision_or_reorder_tail() {
        let mut store = store();
        let first = request();
        let second = request();
        let first_nonce = first.nonce;
        let second_nonce = second.nonce;
        let mut dto = canonical(&first, 20);
        dto.revision = 2;
        let id = dto.message.id;
        store.apply_delivery(DeliveryEvent::Restored(vec![
            PendingMessage {
                request: first,
                error: None,
            },
            PendingMessage {
                request: second,
                error: None,
            },
        ]));
        store.apply_delivery(DeliveryEvent::Accepted(SendAck {
            conversation: IDENTITY,
            nonce: first_nonce,
            message: dto.clone(),
        }));
        let mut stale = dto;
        stale.revision = 1;
        stale.message.text = "stale".into();
        store.merge_remote(CONV, stale);
        store.invalidate_views(CONV);
        let master = store.master_ref(CONV).unwrap();
        assert_eq!(
            master.keys().copied().collect::<Vec<_>>(),
            vec![id, second_nonce]
        );
        assert_eq!(master.get(&id).unwrap().text, "retained draft");
        assert_eq!(
            store.delivery_state(CONV, second_nonce),
            Some(&DeliveryState::Pending)
        );
    }
}

/// Прокрутка настоящей истории: рантайм, SQLite-кэш и fake-сервер вместе.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod history_tests {
    use super::*;
    use crate::message_runtime::MessageRuntime;
    use crate::message_server::native::FakeMessageServer;
    use crate::message_server::{LATEST_SEQUENCE, PAGE_SIZE};
    use crate::storage::{CacheScope, DatabaseLocation, MessageCache};
    use crate::voxy_ui::message_store::Position;

    const CONV: ConvKey = ConvKey::Chat(1);
    const IDENTITY: ConversationId = ConversationId::Chat(1);
    const KEY: ViewKey = (CONV, 0);

    fn cache(tag: u8) -> MessageCache {
        MessageCache::start(
            DatabaseLocation::Memory,
            CacheScope {
                tenant: [tag; 16],
                account: [tag + 1; 16],
            },
            1,
            2,
        )
        .unwrap()
    }

    /// Маленькие лимиты, чтобы выгрузка срабатывала за считанные страницы.
    fn small_cfg() -> StoreConfig {
        StoreConfig {
            max_messages: 300,
            keep_radius: 60,
            tail_keep: 60,
        }
        .sanitized()
    }

    async fn store() -> MessageViewStore {
        let server = FakeMessageServer::ready(cache(50)).await.unwrap();
        let runtime = MessageRuntime::start(cache(10), server, || {}).unwrap();
        let mut store = MessageViewStore::default();
        store.attach_runtime(runtime, [(CONV, IDENTITY)]);
        store.cfg = small_cfg();
        store
    }

    /// Один кадр панели: опрос рантайма, окна, запросы страниц, выгрузка.
    async fn frame(store: &mut MessageViewStore, n: u64) {
        store.begin_message_view(KEY, n, 0.0, 400.0);
        tokio::time::sleep(std::time::Duration::from_millis(4)).await;
    }

    fn view_segment_edges(
        store: &MessageViewStore,
    ) -> Option<(Position<MessageId>, Position<MessageId>)> {
        let master = store.masters.get(&CONV)?;
        let view = store.message_views.get(&KEY)?;
        let (key, _) = view.seg?;
        let seg = master.segment(key)?;
        Some((seg.first_position()?, seg.last_position()?))
    }

    fn set_anchor(store: &mut MessageViewStore, id: MessageId) {
        store.message_views.get_mut(&KEY).unwrap().anchor = Some(id);
    }

    /// Дождаться, пока вью получит первую страницу.
    async fn load_latest(store: &mut MessageViewStore) -> u64 {
        let mut n = 0;
        while store.message_count(CONV) == 0 {
            n += 1;
            assert!(n < 2_000, "последняя страница не пришла");
            frame(store, n).await;
        }
        n
    }

    #[tokio::test]
    async fn scrolling_up_keeps_memory_bounded_and_scrolling_back_down_reloads_via_after() {
        let mut store = store().await;
        let mut n = load_latest(&mut store).await;
        let cfg = store.cfg;
        let page = usize::from(PAGE_SIZE);

        // --- Вверх: панель всё время у верхней границы загруженного.
        let target_sequence = LATEST_SEQUENCE - 25 * i64::from(PAGE_SIZE);
        let mut peak = 0usize;
        let mut evicted_total = 0usize;
        let mut oldest;
        loop {
            n += 1;
            assert!(n < 20_000, "не дошли до глубины: застряли");
            frame(&mut store, n).await;
            evicted_total += store.drain_evicted().len();
            peak = peak.max(store.message_count(CONV));
            let (first, _) = view_segment_edges(&store).expect("сегмент вью");
            oldest = first;
            if first.sequence <= target_sequence {
                break;
            }
            set_anchor(&mut store, first.id);
        }
        assert!(
            peak <= cfg.max_messages + page,
            "в памяти {peak} сообщений при пороге {}",
            cfg.max_messages
        );
        assert!(evicted_total > 0, "выгрузка должна была сработать");
        assert!(
            store.revisions.len() <= store.message_count(CONV),
            "ревизии выгруженных сообщений забыты: {} против {}",
            store.revisions.len(),
            store.message_count(CONV)
        );
        let _ = oldest;

        // --- Вниз: панель у нижней границы своего сегмента; недостающее догружается `After`.
        let mut guard = 0;
        loop {
            guard += 1;
            assert!(guard < 2_000, "не вернулись к хвосту");
            n += 1;
            frame(&mut store, n).await;
            evicted_total += store.drain_evicted().len();
            peak = peak.max(store.message_count(CONV));
            let master = store.masters.get(&CONV).unwrap();
            let seg = store.message_views[&KEY].seg.unwrap().0;
            if master.tail() == Some(seg) {
                break;
            }
            let (_, last) = view_segment_edges(&store).unwrap();
            set_anchor(&mut store, last.id);
        }
        assert!(
            peak <= cfg.max_messages + page,
            "после возврата вниз в памяти {peak} сообщений"
        );

        // Содержимое сегмента, в котором оказалась панель, — непрерывный отрезок истории.
        let master = store.masters.get(&CONV).unwrap();
        let seg = master
            .segment(store.message_views[&KEY].seg.unwrap().0)
            .unwrap();
        let seqs: Vec<i64> = (0..seg.len()).filter_map(|i| seg.sequence_at(i)).collect();
        assert!(
            seqs.windows(2).all(|w| w[1] == w[0] + 1),
            "дыра в загруженном сегменте"
        );
        assert_eq!(seg.newer(), Edge::Closed, "панель вернулась к хвосту");
    }

    #[tokio::test]
    async fn pages_for_a_region_that_was_unloaded_meanwhile_are_dropped() {
        let mut store = store().await;
        let mut n = load_latest(&mut store).await;
        // Дойти вверх до выгрузки, потом отвернуться: все панели у низа.
        for _ in 0..400 {
            n += 1;
            frame(&mut store, n).await;
            store.drain_evicted();
            let (first, _) = view_segment_edges(&store).unwrap();
            set_anchor(&mut store, first.id);
            if store.message_count(CONV) > 200 {
                break;
            }
        }
        // Страница с курсором, которого нет в памяти, отбрасывается и не плодит сегментов.
        let before = store.masters[&CONV].segment_count();
        let ghost = MessageId::new_v4();
        store.ingest_remote_page(
            CONV,
            crate::message_server::Before {
                conversation: IDENTITY,
                cursor: Some(crate::message_server::Cursor {
                    sequence: 10,
                    id: ghost,
                }),
            }
            .into(),
            crate::message_server::Page {
                messages: Vec::new(),
                has_older: true,
                has_newer: true,
            },
        );
        assert_eq!(store.masters[&CONV].segment_count(), before);
    }
}
