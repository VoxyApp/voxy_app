//! Single L1 owner of current message revisions, pane views, and mock history.
//!
//! Payload mutation and its window/geometry/history effects stay inside one
//! exclusive store borrow. Frames retain immutable Arc snapshots of old revisions.

use std::sync::Arc;

use rustc_hash::FxHashMap;
use voxy_common::str::shared::SharedStr;

use lib_protocol::identifiers::MessageId;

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

    /// Drain at most four pages once per frame. Background completion requests repaint.
    pub fn tick_runtime(&mut self, frame: u64) {
        if self.runtime_frame == Some(frame) {
            return;
        }
        self.runtime_frame = Some(frame);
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
                    let master = self.masters.entry(conv).or_default();
                    let mut merged =
                        MessageMaster::with_capacity(page.messages.len() + master.len());
                    for dto in page.messages {
                        merged.insert(dto.message.id, Arc::new(dto.message));
                    }
                    merged.extend(master.drain(..));
                    *master = merged;
                    for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
                        view.view.invalidate();
                    }
                }
            }
        }
        // Producer completion wakes handle latency. Only a saturated drain budget
        // needs another frame: previously coalesced wakes may cover more pages.
        if drained == 4
            && let Some(runtime) = &self.runtime
        {
            runtime.request_repaint();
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
        if let Some(message) = initial {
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
        let id = crate::voxy_ui::data::mock::next_message_id(master);
        let mut message = build(id);
        message.id = id;
        master.insert(id, Arc::new(message));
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
            master.insert(id, Arc::new(mock_message(&mut rng, id, is_channel)));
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
            merged.insert(id, Arc::new(mock_message(&mut rng, id, is_channel)));
        }
        merged.extend(master.drain(..));
        *master = merged;
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.invalidate();
        }
    }
}
