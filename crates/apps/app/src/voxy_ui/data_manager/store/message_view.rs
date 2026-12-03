//! Message-view lifecycle store — extracted from the `DataManager` god-object.
//!
//! Owns the `message_views` map and the mock `history` state, plus all methods
//! that operate on them. Methods that need `ChatStore` / `ServerStore` receive
//! them as parameters (the store does not own them).

use std::sync::Arc;

use rustc_hash::FxHashMap;

use lib_protocol::identifiers::MessageId;

use crate::voxy_ui::data::message_view::{
    MessageMaster, MessageView, ViewFrame, ViewReport, master_mut, master_ref,
};
use crate::voxy_ui::data::mock::{
    FAKE_HISTORY_MESSAGES, MOCK_FIRST_PAGE, MOCK_LATENCY_SECS, MOCK_OLDER_PAGE, MockHistory,
    SimpleRng, mock_message, mock_message_id,
};
use crate::voxy_ui::data::types::{ChatMessageItem, ConvKey, ViewKey};
use crate::voxy_ui::{ChatStore, ServerStore};

/// Owns the message-view lifecycle and the mock-history pagination state.
#[derive(Default)]
pub struct MessageViewStore {
    pub message_views: FxHashMap<ViewKey, MessageView>,
    pub history: FxHashMap<ConvKey, MockHistory>,
}

impl MessageViewStore {
    pub fn message_views(&self) -> &FxHashMap<ViewKey, MessageView> {
        &self.message_views
    }

    pub fn message_views_mut(&mut self) -> &mut FxHashMap<ViewKey, MessageView> {
        &mut self.message_views
    }

    pub fn history(&self) -> &FxHashMap<ConvKey, MockHistory> {
        &self.history
    }

    pub fn history_mut(&mut self) -> &mut FxHashMap<ConvKey, MockHistory> {
        &mut self.history
    }

    pub fn begin_message_view(
        &mut self,
        chat_store: &mut ChatStore,
        server_store: &mut ServerStore,
        key: ViewKey,
        frame: u64,
        now: f64,
        width: f32,
    ) -> ViewFrame {
        voxy_common::alloc_scope!("dm::begin_view");
        let conv = key.0;
        self.poll_history(chat_store, server_store, now);
        self.prune_message_views(frame);
        self.seed_mock_history(chat_store, server_store, conv);

        let loading_older = self
            .history
            .get(&conv)
            .is_some_and(|h| h.ready_at.is_some());
        let empty = MessageMaster::default();
        let master =
            master_ref(&chat_store.messages_by_chat, &server_store.servers, conv).unwrap_or(&empty);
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
        self.layout_message_view(chat_store, server_store, key, &mut out);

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

    pub fn refresh_message_view(
        &mut self,
        chat_store: &ChatStore,
        server_store: &ServerStore,
        key: ViewKey,
        frame: &mut ViewFrame,
    ) {
        voxy_common::alloc_scope!("dm::refresh_view");
        self.layout_message_view(chat_store, server_store, key, frame);
    }

    fn layout_message_view(
        &mut self,
        chat_store: &ChatStore,
        server_store: &ServerStore,
        key: ViewKey,
        frame: &mut ViewFrame,
    ) {
        let conv = key.0;
        let has_older = self.has_older_messages(conv);
        let empty = MessageMaster::default();
        let master =
            master_ref(&chat_store.messages_by_chat, &server_store.servers, conv).unwrap_or(&empty);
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

    pub fn end_message_view(
        &mut self,
        chat_store: &ChatStore,
        server_store: &ServerStore,
        key: ViewKey,
        report: ViewReport,
    ) -> bool {
        voxy_common::alloc_scope!("dm::end_view");
        let ViewReport {
            mut positions,
            offset,
            viewport_h,
            content_h,
            content_w,
        } = report;
        let at_bottom = offset + viewport_h >= content_h - 1.0;
        let master = master_ref(&chat_store.messages_by_chat, &server_store.servers, key.0);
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
        chat_store: &mut ChatStore,
        server_store: &mut ServerStore,
        conv: ConvKey,
        build: impl FnOnce(MessageId) -> ChatMessageItem,
    ) -> Option<MessageId> {
        let master = master_mut(
            &mut chat_store.messages_by_chat,
            &mut server_store.servers,
            conv,
            true,
        )?;
        let id = crate::voxy_ui::data::mock::next_message_id(master);
        master.insert(id, Arc::new(build(id)));
        let idx = master.len() - 1;
        let master = &*master;
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.view.on_append(master, idx);
        }
        Some(id)
    }

    pub fn update_message(
        &mut self,
        chat_store: &mut ChatStore,
        server_store: &mut ServerStore,
        conv: ConvKey,
        id: MessageId,
        edit: impl FnOnce(&mut ChatMessageItem),
    ) -> bool {
        let Some(master) = master_mut(
            &mut chat_store.messages_by_chat,
            &mut server_store.servers,
            conv,
            false,
        ) else {
            return false;
        };
        let Some(idx) = master.get_index_of(&id) else {
            return false;
        };
        let Some((_, slot)) = master.get_index_mut(idx) else {
            return false;
        };
        edit(Arc::make_mut(slot));
        let updated = Arc::clone(slot);
        for view in self.message_views.values_mut().filter(|v| v.conv == conv) {
            view.heights.invalidate(&id);
            view.view.on_update(idx, &updated);
        }
        true
    }

    pub fn message_count(
        &self,
        chat_store: &ChatStore,
        server_store: &ServerStore,
        conv: ConvKey,
    ) -> usize {
        master_ref(&chat_store.messages_by_chat, &server_store.servers, conv).map_or(0, |m| m.len())
    }

    pub fn has_older_messages(&self, conv: ConvKey) -> bool {
        self.history.get(&conv).is_some_and(|h| h.remaining > 0)
    }

    pub fn history_pending(&self) -> bool {
        self.history.values().any(|h| h.ready_at.is_some())
    }

    fn prune_message_views(&mut self, frame: u64) {
        self.message_views
            .retain(|_, v| v.last_frame.saturating_add(1) >= frame);
    }

    fn request_older(&mut self, conv: ConvKey, now: f64) {
        if let Some(h) = self.history.get_mut(&conv)
            && h.seeded
            && h.remaining > 0
            && h.ready_at.is_none()
        {
            h.ready_at = Some(now + MOCK_LATENCY_SECS);
        }
    }

    fn poll_history(
        &mut self,
        chat_store: &mut ChatStore,
        server_store: &mut ServerStore,
        now: f64,
    ) {
        let ready: Vec<ConvKey> = self
            .history
            .iter()
            .filter(|(_, h)| h.ready_at.is_some_and(|t| t <= now))
            .map(|(k, _)| *k)
            .collect();
        for conv in ready {
            self.load_older_page(chat_store, server_store, conv);
        }
    }

    fn seed_mock_history(
        &mut self,
        chat_store: &mut ChatStore,
        server_store: &mut ServerStore,
        conv: ConvKey,
    ) {
        let Some(h) = self.history.get_mut(&conv) else {
            return;
        };
        if h.seeded {
            return;
        }
        h.seeded = true;
        let Some(master) = master_mut(
            &mut chat_store.messages_by_chat,
            &mut server_store.servers,
            conv,
            true,
        ) else {
            return;
        };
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

    fn load_older_page(
        &mut self,
        chat_store: &mut ChatStore,
        server_store: &mut ServerStore,
        conv: ConvKey,
    ) {
        let Some(h) = self.history.get_mut(&conv) else {
            return;
        };
        h.ready_at = None;
        let page = MOCK_OLDER_PAGE.min(h.remaining);
        if page == 0 {
            return;
        }
        let Some(master) = master_mut(
            &mut chat_store.messages_by_chat,
            &mut server_store.servers,
            conv,
            true,
        ) else {
            return;
        };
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
