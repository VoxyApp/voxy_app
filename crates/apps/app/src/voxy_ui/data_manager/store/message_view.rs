//! Single L1 owner of current message revisions, pane views, and mock history.
//!
//! Payload mutation and its window/geometry/history effects stay inside one
//! exclusive store borrow. Frames retain immutable Arc snapshots of old revisions.

use std::sync::Arc;

use rustc_hash::FxHashMap;
use voxy_common::str::shared::SharedStr;

use crate::message_runtime::DeliveryEvent;
use crate::message_server::{ConversationId, MessageDto, SendMessage};
use lib_protocol::identifiers::{IdUuid, MessageId};

/// Local durability/server acceptance only; never recipient delivery or read status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryState {
    Saving,
    Pending,
    Failed(SharedStr),
    Accepted,
}

#[derive(Debug)]
struct LocalSend {
    message: Arc<ChatMessageItem>,
    canonical: Option<MessageId>,
    state: DeliveryState,
}

#[derive(Debug)]
struct RemoteRevision {
    sequence: i64,
    revision: i64,
    nonce: Option<MessageId>,
}

use crate::voxy_ui::data::message_view::{MessageMaster, MessageView, ViewFrame, ViewReport};
use crate::voxy_ui::data::mock::{
    FAKE_HISTORY_MESSAGES, MOCK_FIRST_PAGE, MOCK_LATENCY_SECS, MOCK_OLDER_PAGE, MockHistory,
    SimpleRng, mock_message, mock_message_id,
};
use crate::voxy_ui::data::types::{ChatMessageItem, ConvKey, ViewKey};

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
}

/// Выдать следующую локальную ревизию (0 зарезервирован за «не выдана»).
fn next_rev(clock: &mut u32) -> u32 {
    *clock = clock.wrapping_add(1).max(1);
    *clock
}

#[derive(Debug)]
struct RemoteHistory {
    identity: crate::message_server::ConversationId,
    cursor: Option<crate::message_server::Cursor>,
    started: bool,
    has_older: bool,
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
                        cursor: None,
                        started: false,
                        has_older: true,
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
                cursor: None,
                started: false,
                has_older: true,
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
            let Some((&conv, state)) = self
                .remote
                .iter_mut()
                .find(|(_, state)| state.identity == event.request.conversation)
            else {
                continue;
            };
            match event.result {
                Err(error) => state.error = Some(error.into()),
                Ok(page) => {
                    state.started = true;
                    state.has_older = page.has_older;
                    state.error = None;
                    if let Some(first) = page.messages.first() {
                        state.cursor = Some(crate::message_server::Cursor {
                            sequence: first.sequence,
                            id: first.message.id,
                        });
                    }
                    for dto in page.messages {
                        self.merge_remote(conv, dto);
                    }
                    self.order_remote(conv);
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
    }

    pub fn retry_message(&mut self, conv: ConvKey, id: MessageId) {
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
                        for (&id, _) in self.masters.get(&view.conv).into_iter().flatten() {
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
                    self.masters
                        .entry(conv)
                        .or_default()
                        .insert(request.nonce, Arc::clone(&message));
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
                self.order_remote(conv);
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
                if let Some(send) = self.sends.get_mut(&(conv, nonce)) {
                    send.state = DeliveryState::Accepted;
                }
                self.invalidate_delivery(conv, id);
                self.order_remote(conv);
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

    fn merge_remote(&mut self, conv: ConvKey, dto: MessageDto) {
        let id = dto.message.id;
        if let Some(nonce) = dto.nonce {
            let old = self.sends.get_mut(&(conv, nonce)).map(|send| {
                let old = send.canonical.unwrap_or(nonce);
                send.canonical = Some(id);
                old
            });
            if let Some(old) = old.filter(|old| *old != id) {
                self.masters.entry(conv).or_default().shift_remove(&old);
                self.remap_message(conv, old, id);
            }
        }
        if self
            .revisions
            .get(&(conv, id))
            .is_some_and(|r| r.revision >= dto.revision)
        {
            return;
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
        self.masters
            .entry(conv)
            .or_default()
            .insert(id, Arc::new(message));
        self.invalidate_delivery(conv, id);
    }

    fn remap_message(&mut self, conv: ConvKey, old: MessageId, id: MessageId) {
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

    fn order_remote(&mut self, conv: ConvKey) {
        if let Some(master) = self.masters.get_mut(&conv) {
            // Stable ordering leaves all optimistic records in original send order at the tail.
            master.sort_by(|a, _, b, _| {
                self.revisions
                    .get(&(conv, *a))
                    .map(|r| r.sequence)
                    .unwrap_or(i64::MAX)
                    .cmp(
                        &self
                            .revisions
                            .get(&(conv, *b))
                            .map(|r| r.sequence)
                            .unwrap_or(i64::MAX),
                    )
            });
        }
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.invalidate();
        }
    }

    pub fn runtime_error(&self, conv: ConvKey) -> Option<&str> {
        self.remote
            .get(&conv)
            .and_then(|state| state.error.as_deref())
    }

    pub fn retry_history(&mut self, conv: ConvKey) {
        if let Some(state) = self.remote.get_mut(&conv) {
            state.error = None;
        }
        self.request_remote(conv);
    }

    fn request_remote(&mut self, conv: ConvKey) {
        let (Some(runtime), Some(state)) = (self.runtime.as_mut(), self.remote.get_mut(&conv))
        else {
            return;
        };
        if !state.has_older || state.error.is_some() {
            return;
        }
        if let Err(error) = runtime.request(crate::message_server::Before {
            conversation: state.identity,
            cursor: state.cursor,
        }) {
            state.error = Some(error.into());
        }
    }

    pub fn with_mock_history(history: FxHashMap<ConvKey, MockHistory>) -> Self {
        Self {
            history,
            ..Self::default()
        }
    }

    pub fn master_ref(&self, conv: ConvKey) -> Option<&MessageMaster> {
        self.masters.get(&conv)
    }

    pub fn clear_views(&mut self) {
        self.message_views.clear();
    }

    #[cfg(test)]
    pub fn has_view(&self, key: ViewKey) -> bool {
        self.message_views.contains_key(&key)
    }

    /// Register a newly created conversation without replacing existing revisions.
    pub fn ensure_conversation(&mut self, conv: ConvKey, initial: Option<ChatMessageItem>) {
        let std::collections::hash_map::Entry::Vacant(entry) = self.masters.entry(conv) else {
            return;
        };
        let mut master = MessageMaster::default();
        let initial = if self.runtime.is_some() {
            None
        } else {
            initial
        };
        if let Some(mut message) = initial {
            message.rev = next_rev(&mut self.rev_clock);
            master.insert(message.id, Arc::new(message));
            if let Some(history) = self.history.get_mut(&conv) {
                history.seeded = true;
                history.remaining = 0;
                history.ready_at = None;
            }
        }
        entry.insert(master);
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.invalidate();
        }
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
        let master = self.masters.get(&conv).unwrap_or(&empty);
        let len = master.len();

        let view = self
            .message_views
            .entry(key)
            .or_insert_with(|| MessageView::new(conv));
        view.last_frame = frame;
        view.heights.set_width(width);

        let anchor_idx = view
            .anchor
            .and_then(|id| master.get_index_of(&id))
            .unwrap_or(len.saturating_sub(1));
        view.view.sync(master, anchor_idx);

        let mut out = ViewFrame {
            windows: view.view.windows().clone(),
            above_px: 0.0,
            below_px: 0.0,
            scroll_to: None,
            is_empty: len == 0,
            loading_older,
            positions: std::mem::take(&mut view.positions),
            content_width: view.content_width,
            residual_scroll: view.scroll_to.take(),
        };
        self.layout_message_view(key, &mut out);

        let holds_oldest = out
            .windows
            .iter()
            .flatten()
            .next()
            .is_some_and(|w| w.start_idx() == 0);
        if holds_oldest && !out.is_empty {
            self.request_older(conv, now);
        }
        out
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
        }
    }

    pub fn refresh_message_view(&mut self, key: ViewKey, frame: &mut ViewFrame) {
        voxy_common::alloc_scope!("dm::refresh_view");
        self.layout_message_view(key, frame);
    }

    fn layout_message_view(&mut self, key: ViewKey, frame: &mut ViewFrame) {
        let conv = key.0;
        let has_older = self.has_older_messages(conv);
        let empty = MessageMaster::default();
        let master = self.masters.get(&conv).unwrap_or(&empty);
        let len = master.len();
        let Some(view) = self.message_views.get_mut(&key) else {
            return;
        };

        let (span_start, span_end) = view.view.span().unwrap_or((len, len));
        view.fake_above_px = if has_older {
            FAKE_HISTORY_MESSAGES * view.heights.avg()
        } else {
            0.0
        };

        frame.scroll_to = frame.residual_scroll;
        view.applied_shift = 0.0;
        if let (Some((anchor_id, prev_model)), Some(offset)) =
            (view.anchor_model_y, view.offset_eff)
            && let Some(idx) = master.get_index_of(&anchor_id)
        {
            let model_now = view.fake_above_px + view.heights.range_height(master, 0, idx);
            let delta = model_now - prev_model;
            if delta.abs() > 0.5 {
                view.applied_shift = delta;
                frame.scroll_to = Some((offset + delta).max(0.0));
            }
        }

        frame.above_px = view.fake_above_px + view.heights.range_height(master, 0, span_start);
        frame.below_px = view.heights.range_height(master, span_end, len);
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
        let at_bottom = offset + viewport_h >= content_h - 1.0;
        let master = self.masters.get(&key.0);
        let Some(view) = self.message_views.get_mut(&key) else {
            return false;
        };
        for &(id, top, bottom) in &positions {
            view.heights.record(id, bottom - top);
        }
        let outcome = view
            .tracker
            .end_frame(&positions, offset, at_bottom, view.applied_shift);
        let mut scroll_to = outcome.scroll_to;
        if view.fake_above_px > 0.0 && scroll_to.unwrap_or(offset) < view.fake_above_px - 0.5 {
            scroll_to = Some(view.fake_above_px);
        }
        view.scroll_to = scroll_to;
        view.content_width = content_w;
        view.offset_eff = Some(scroll_to.unwrap_or(offset));
        view.anchor = outcome.anchor;
        view.anchor_model_y = match (outcome.anchor, master) {
            (Some(id), Some(master)) if !at_bottom => master.get_index_of(&id).map(|idx| {
                (
                    id,
                    view.fake_above_px + view.heights.range_height(master, 0, idx),
                )
            }),
            _ => None,
        };
        positions.clear();
        view.positions = positions;
        scroll_to.is_some()
    }

    pub fn push_message(
        &mut self,
        conv: ConvKey,
        build: impl FnOnce(MessageId) -> ChatMessageItem,
    ) -> Option<MessageId> {
        let master = self.masters.entry(conv).or_default();
        let id = if self.runtime.is_some() {
            MessageId::new_v4()
        } else {
            crate::voxy_ui::data::mock::next_message_id(master)
        };
        let mut message = build(id);
        message.id = id;
        message.rev = next_rev(&mut self.rev_clock);
        let message = Arc::new(message);
        master.insert(id, Arc::clone(&message));
        if self.runtime.is_some() {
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
        let idx = master.len() - 1;
        let master = &*master;
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.on_append(master, idx);
        }
        if self.runtime.is_some() {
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
        let Some(master) = self.masters.get_mut(&conv) else {
            return false;
        };
        let Some(idx) = master.get_index_of(&id) else {
            return false;
        };
        let Some((_, slot)) = master.get_index_mut(idx) else {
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
            view.view.on_update(idx, &updated);
        }
        true
    }

    pub fn message_count(&self, conv: ConvKey) -> usize {
        self.masters.get(&conv).map_or(0, |m| m.len())
    }

    pub fn has_older_messages(&self, conv: ConvKey) -> bool {
        if self.runtime.is_some() {
            return self.remote.get(&conv).is_some_and(|s| s.has_older);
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

    fn request_older(&mut self, conv: ConvKey, now: f64) {
        if self.runtime.is_some() {
            self.request_remote(conv);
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

    fn poll_history(&mut self, now: f64) {
        let ready: Vec<ConvKey> = self
            .history
            .iter()
            .filter(|(_, h)| h.ready_at.is_some_and(|t| t <= now))
            .map(|(k, _)| *k)
            .collect();
        for conv in ready {
            self.load_older_page(conv);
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
        let master = self.masters.entry(conv).or_default();
        if !master.is_empty() {
            h.remaining = 0;
            return;
        }
        let page = MOCK_FIRST_PAGE.min(h.remaining);
        h.remaining -= page;
        let is_channel = matches!(conv, ConvKey::Channel { .. });
        let mut rng = SimpleRng::new();
        for n in h.remaining..h.remaining + page {
            let id = mock_message_id(n);
            let mut message = mock_message(&mut rng, id, is_channel);
            message.rev = next_rev(&mut self.rev_clock);
            master.insert(id, Arc::new(message));
        }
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
        let master = self.masters.entry(conv).or_default();
        h.remaining -= page;
        let is_channel = matches!(conv, ConvKey::Channel { .. });
        let mut rng = SimpleRng::new();
        let mut merged = MessageMaster::with_capacity(page + master.len());
        for n in h.remaining..h.remaining + page {
            let id = mock_message_id(n);
            let mut message = mock_message(&mut rng, id, is_channel);
            message.rev = next_rev(&mut self.rev_clock);
            merged.insert(id, Arc::new(message));
        }
        merged.extend(master.drain(..));
        *master = merged;
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.invalidate();
        }
    }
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
                cursor: None,
                started: true,
                has_older: false,
                error: None,
            },
        );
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
        store.order_remote(CONV);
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
        store.order_remote(CONV);
        let master = store.master_ref(CONV).unwrap();
        assert_eq!(
            master.keys().copied().collect::<Vec<_>>(),
            vec![id, second_nonce]
        );
        assert_eq!(master[&id].text, "retained draft");
        assert_eq!(
            store.delivery_state(CONV, second_nonce),
            Some(&DeliveryState::Pending)
        );
    }
}
