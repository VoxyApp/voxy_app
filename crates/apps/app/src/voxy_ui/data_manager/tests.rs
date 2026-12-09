//! Message-view tests extracted from `data_manager.rs` to keep that file under 2000 lines.

#[cfg(not(target_arch = "wasm32"))]
mod native_runtime_tests {
    use super::super::*;
    use crate::message_runtime::MessageRuntime;
    use crate::message_server::{self, Before, MessageDto, MessageServer, Page};
    use crate::storage::{CacheScope, DatabaseLocation, MessageCache};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    struct RecordingServer(Arc<Mutex<Vec<Before>>>);
    impl MessageServer for RecordingServer {
        async fn before(&mut self, request: Before) -> Result<Page, String> {
            self.0.lock().map_err(|e| e.to_string())?.push(request);
            tokio::time::sleep(std::time::Duration::from_millis(75)).await;
            let message = mock_message(&mut SimpleRng::new(), MessageId::new_v4(), false);
            Ok(Page {
                messages: vec![MessageDto {
                    nonce: None,
                    version: message_server::PAYLOAD_VERSION,
                    sequence: message_server::LATEST_SEQUENCE,
                    revision: 1,
                    message,
                }],
                has_older: false,
                has_newer: false,
            })
        }
    }

    fn runtime_cache() -> MessageCache {
        MessageCache::start(
            DatabaseLocation::Memory,
            CacheScope {
                tenant: [31; 16],
                account: [32; 16],
            },
            1,
            2,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn optimistic_send_is_immediate_and_failed_retry_keeps_nonce() {
        let runtime = MessageRuntime::start(
            runtime_cache(),
            RecordingServer(Arc::new(Mutex::new(Vec::new()))),
            || {},
        )
        .unwrap();
        let mut dm = DataManager::default();
        dm.attach_message_runtime(runtime);
        let conv = ConvKey::Chat(1);
        let nonce = dm
            .push_message(conv, |id| {
                let mut item = mock_message(&mut SimpleRng::new(), id, false);
                item.is_own = true;
                item.text = "never lose this draft".into();
                item
            })
            .unwrap();
        assert_eq!(dm.message_count(conv), 1);
        assert_eq!(dm.delivery_state(conv, nonce), Some(&DeliveryState::Saving));
        let snapshot = Arc::clone(dm.master_ref(conv).unwrap().get(&nonce).unwrap());
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            for frame in 1.. {
                dm.tick_message_runtime(frame);
                if matches!(
                    dm.delivery_state(conv, nonce),
                    Some(DeliveryState::Failed(_))
                ) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        dm.retry_message(conv, nonce);
        assert_eq!(dm.delivery_state(conv, nonce), Some(&DeliveryState::Saving));
        assert_eq!(dm.message_count(conv), 1);
        assert!(Arc::ptr_eq(
            &snapshot,
            dm.master_ref(conv).unwrap().get(&nonce).unwrap()
        ));
        dm.take_message_runtime().unwrap().shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn full_send_queue_retains_failed_record_and_nonce() {
        let runtime = MessageRuntime::start(
            runtime_cache(),
            RecordingServer(Arc::new(Mutex::new(Vec::new()))),
            || {},
        )
        .unwrap();
        let mut dm = DataManager::default();
        dm.attach_message_runtime(runtime);
        let conv = ConvKey::Chat(1);
        // No await: the worker cannot drain the bounded queue on this executor yet.
        let ids: Vec<_> = (0..40)
            .map(|_| {
                dm.push_message(conv, |id| mock_message(&mut SimpleRng::new(), id, false))
                    .unwrap()
            })
            .collect();
        assert_eq!(dm.message_count(conv), 40);
        let nonce = ids[39];
        assert!(matches!(
            dm.delivery_state(conv, nonce),
            Some(DeliveryState::Failed(_))
        ));
        dm.retry_message(conv, nonce);
        assert_eq!(dm.message_count(conv), 40);
        assert!(dm.master_ref(conv).unwrap().contains_key(&nonce));
        dm.take_message_runtime().unwrap().shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn shutdown_without_runtime_acknowledges_success() {
        let mut dm = DataManager::default();
        let (sender, receiver) = crossfire::oneshot::oneshot();
        dm.shutdown_message_runtime(sender);
        assert_eq!(receiver.await.unwrap(), Ok(()));
    }

    #[tokio::test]
    async fn attached_runtime_does_not_seed_and_ten_panes_share_one_fetch() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let cache = MessageCache::start(
            DatabaseLocation::Memory,
            CacheScope {
                tenant: [1; 16],
                account: [2; 16],
            },
            1,
            2,
        )
        .unwrap();
        let wakes = Arc::new(AtomicUsize::new(0));
        let completion_wakes = Arc::clone(&wakes);
        let runtime = MessageRuntime::start(cache, RecordingServer(Arc::clone(&seen)), move || {
            completion_wakes.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        let mut dm = DataManager::default();
        let conv = ConvKey::Channel {
            server_idx: 0,
            channel_id: 101,
        };
        let stable_server = dm.servers_ref()[0].id;
        dm.attach_message_runtime(runtime);
        for pane in 0..10 {
            assert!(dm.begin_message_view((conv, pane), 1, 0.0, 400.0).is_empty);
        }
        assert_eq!(dm.message_count(conv), 0);
        // No await: the producer has not run. Merely pending work must not repaint.
        for frame in 2..12 {
            dm.tick_message_runtime(frame);
        }
        assert_eq!(wakes.load(Ordering::SeqCst), 0);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut frame = 12;
            while dm.message_count(conv) == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                dm.tick_message_runtime(frame);
                frame += 1;
            }
        })
        .await
        .unwrap();
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].conversation,
            message_server::ConversationId::Channel {
                server_id: stable_server,
                channel_id: 101,
            }
        );
        drop(requests);
        assert_eq!(dm.message_count(conv), 1);
        assert!(!dm.has_older_messages(conv));
        let first = dm.begin_message_view((conv, 0), 100, 1.0, 400.0);
        let second = dm.begin_message_view((conv, 1), 100, 1.0, 400.0);
        assert!(Arc::ptr_eq(
            first.messages().next().unwrap(),
            second.messages().next().unwrap()
        ));
        let (sender, receiver) = crossfire::oneshot::oneshot();
        dm.shutdown_message_runtime(sender);
        tokio::time::timeout(std::time::Duration::from_secs(5), receiver)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        // A second close has no owned runtime and must still acknowledge.
        let (sender, receiver) = crossfire::oneshot::oneshot();
        dm.shutdown_message_runtime(sender);
        assert_eq!(receiver.await.unwrap(), Ok(()));
    }
}

#[cfg(test)]
mod message_view_tests {

    use std::sync::Arc;

    use lib_protocol::identifiers::{IdUuid, MessageId};

    use crate::voxy_ui::data_manager::{
        ChatMessageItem, ConvKey, DataManager, MOCK_FIRST_PAGE, MOCK_HISTORY_TOTAL,
        MOCK_LATENCY_SECS, MOCK_OLDER_PAGE, ViewFrame, ViewKey, ViewReport,
    };

    const CHAT: ConvKey = ConvKey::Chat(1);
    const OTHER: ConvKey = ConvKey::Chat(2);
    const KEY: ViewKey = (CHAT, 0);

    fn item(id: MessageId, text: &str) -> ChatMessageItem {
        ChatMessageItem {
            id,
            author: "тест".into(),
            is_own: true,
            text: text.into(),
            timestamp: "сейчас".into(),
            attachment: None,
            reactions: Vec::new(),
            rev: 0,
        }
    }

    fn last_text(frame: &ViewFrame) -> Option<String> {
        frame.messages().last().map(|m| m.text.clone())
    }

    fn oldest_id(dm: &DataManager, conv: ConvKey) -> MessageId {
        let master = dm.master_ref(conv).expect("беседа есть");
        *master.iter().next().expect("не пусто").0
    }

    fn scroll_to_oldest(dm: &mut DataManager, key: ViewKey) {
        let id = oldest_id(dm, key.0);
        dm.end_message_view(
            key,
            ViewReport {
                positions: vec![(id, 0.0, 100.0)],
                offset: 0.0,
                viewport_h: 300.0,
                content_h: 100_000.0,
                content_w: 480.0,
            },
        );
    }

    #[test]
    fn editing_a_message_invalidates_heights_in_all_ten_views() {
        let mut dm = DataManager::default();
        let frames: Vec<_> = (0..10)
            .map(|pane| dm.begin_message_view((CHAT, pane), 1, 0.0, 500.0))
            .collect();
        let original = frames[0].messages().last().unwrap();
        let id = original.id;
        let old_text = original.text.clone();
        for (pane, frame) in frames.iter().enumerate() {
            assert!(Arc::ptr_eq(original, frame.messages().last().unwrap()));
            dm.record_heights((CHAT, pane as u64), &[(id, 100.0)]);
            assert!(dm.is_height_known((CHAT, pane as u64), id));
        }

        assert!(dm.update_message(CHAT, id, |message| message.text = "edited".into()));
        assert_eq!(original.text, old_text, "old snapshots remain immutable");
        for pane in 0..10 {
            assert!(!dm.is_height_known((CHAT, pane), id));
            let frame = dm.begin_message_view((CHAT, pane), 2, 0.0, 500.0);
            let updated = frame.messages().last().unwrap();
            assert_eq!(updated.text, "edited");
            assert!(!Arc::ptr_eq(original, updated));
            assert!(Arc::ptr_eq(
                dm.master_ref(CHAT).unwrap().get(&id).unwrap(),
                updated
            ));
        }
    }

    #[test]
    fn chat_and_channels_with_colliding_ids_are_isolated() {
        let mut dm = DataManager::default();
        let conversations = [
            CHAT,
            ConvKey::Channel {
                server_idx: 0,
                channel_id: 1,
            },
            ConvKey::Channel {
                server_idx: 1,
                channel_id: 1,
            },
        ];
        let ids: Vec<_> = conversations
            .iter()
            .map(|&conv| {
                dm.begin_message_view((conv, 0), 1, 0.0, 500.0);
                dm.push_message(conv, |id| item(id, "before")).unwrap()
            })
            .collect();
        // IDs may collide across conversations; only ConvKey scopes the revision.
        assert_eq!(ids[1], ids[2]);
        assert!(dm.update_message(conversations[1], ids[1], |m| m.text = "channel edit".into()));
        for (index, &conv) in conversations.iter().enumerate() {
            let frame = dm.begin_message_view((conv, 0), 2, 0.0, 500.0);
            assert_eq!(
                last_text(&frame).as_deref(),
                Some(if index == 1 { "channel edit" } else { "before" })
            );
            assert_eq!(
                dm.message_count(conv),
                if index == 0 { MOCK_FIRST_PAGE + 1 } else { 1 }
            );
        }
        assert!(
            dm.push_message(
                ConvKey::Channel {
                    server_idx: usize::MAX,
                    channel_id: 1
                },
                |id| item(id, "invalid")
            )
            .is_none()
        );
    }

    #[test]
    fn ten_channel_panes_share_revisions_but_keep_independent_geometry() {
        let mut dm = DataManager::default();
        let conv = ConvKey::Channel {
            server_idx: 0,
            channel_id: 101,
        };
        let frames: Vec<_> = (0..10)
            .map(|pane| dm.begin_message_view((conv, pane), 1, 0.0, 400.0 + pane as f32 * 10.0))
            .collect();
        let original = frames[0].messages().last().unwrap();
        let id = original.id;
        for (pane, frame) in frames.iter().enumerate() {
            assert!(Arc::ptr_eq(original, frame.messages().last().unwrap()));
            dm.record_heights((conv, pane as u64), &[(id, 100.0 + pane as f32)]);
        }
        dm.begin_message_view((conv, 0), 2, 0.0, 800.0);
        assert!(!dm.is_height_known((conv, 0), id));
        assert!(dm.is_height_known((conv, 1), id));
        assert!(dm.update_message(conv, id, |m| m.text = "channel revision".into()));
        for pane in 0..10 {
            assert!(!dm.is_height_known((conv, pane), id));
            let frame = dm.begin_message_view((conv, pane), 2, 0.0, 500.0);
            let current = frame.messages().last().unwrap();
            assert_eq!(current.text, "channel revision");
            assert!(Arc::ptr_eq(
                current,
                dm.master_ref(conv).unwrap().get(&id).unwrap()
            ));
            assert!(!Arc::ptr_eq(original, current));
        }
        let appended = dm
            .push_message(conv, |id| item(id, "append to ten"))
            .unwrap();
        for pane in 0..10 {
            let frame = dm.begin_message_view((conv, pane), 3, 0.0, 500.0);
            let current = frame.messages().last().unwrap();
            assert_eq!(current.id, appended);
            assert!(Arc::ptr_eq(
                current,
                dm.master_ref(conv).unwrap().get(&appended).unwrap()
            ));
        }
        assert_eq!(frames[0].messages().last().unwrap().id, id);
    }

    #[test]
    fn history_prepend_preserves_retained_revisions_for_chat_and_channel() {
        for conv in [
            CHAT,
            ConvKey::Channel {
                server_idx: 0,
                channel_id: 101,
            },
        ] {
            let mut dm = DataManager::default();
            let key = (conv, 0);
            let snapshot = dm.begin_message_view(key, 1, 0.0, 500.0);
            let original = snapshot.messages().last().unwrap();
            let id = original.id;
            let original_text = original.text.clone();
            assert!(dm.update_message(conv, id, |m| m.text = "retained edit".into()));
            scroll_to_oldest(&mut dm, key);
            dm.begin_message_view(key, 2, 0.0, 500.0);
            dm.begin_message_view(key, 3, MOCK_LATENCY_SECS + 0.01, 500.0);
            let master = dm.master_ref(conv).unwrap();
            assert_eq!(master.len(), MOCK_FIRST_PAGE + MOCK_OLDER_PAGE);
            assert!(
                master
                    .keys()
                    .zip(master.keys().skip(1))
                    .all(|(a, b)| a.as_uuid() < b.as_uuid())
            );
            assert_eq!(master.get(&id).unwrap().text, "retained edit");
            assert_eq!(original.text, original_text);
            assert_eq!(snapshot.messages().count(), MOCK_FIRST_PAGE);
            for old in snapshot.messages().filter(|m| m.id != id) {
                assert!(Arc::ptr_eq(old, master.get(&old.id).unwrap()));
            }
        }
    }

    #[test]
    fn first_append_resolves_unseeded_history_and_preserves_identity() {
        let mut dm = DataManager::default();
        let wrong_id = MessageId::from_u128(1);
        let id = dm.push_message(CHAT, |_| item(wrong_id, "first")).unwrap();
        assert!(!dm.has_older_messages(CHAT));
        assert!(!dm.history_pending());
        assert_eq!(dm.master_ref(CHAT).unwrap().get(&id).unwrap().id, id);
        let snapshot = dm.begin_message_view(KEY, 1, 0.0, 500.0);
        assert_eq!(snapshot.messages().count(), 1);
        assert_eq!(snapshot.above_px, 0.0);
        assert!(dm.update_message(CHAT, id, |m| {
            m.id = wrong_id;
            m.text = "edit".into();
        }));
        let frame = dm.begin_message_view(KEY, 2, 0.0, 500.0);
        assert_eq!(frame.messages().last().unwrap().id, id);
        assert_eq!(snapshot.messages().last().unwrap().text, "first");
    }

    #[test]
    fn first_open_shows_newest_page_and_pretends_there_is_more() {
        let mut dm = DataManager::default();
        let frame = dm.begin_message_view(KEY, 1, 0.0, 500.0);
        assert!(!frame.is_empty);
        assert_eq!(frame.messages().count(), MOCK_FIRST_PAGE);
        assert_eq!(dm.message_count(CHAT), MOCK_FIRST_PAGE);
        assert!(dm.has_older_messages(CHAT));
        assert!(
            frame.above_px > 0.0,
            "полоса прокрутки изображает длинную историю"
        );
        assert_eq!(frame.below_px, 0.0);
    }

    #[test]
    fn empty_conversation_has_no_windows_and_no_fake_history() {
        let mut dm = DataManager::default();
        let key = (ConvKey::Chat(9999), 0);
        let frame = dm.begin_message_view(key, 1, 0.0, 500.0);
        assert!(frame.is_empty);
        assert_eq!(frame.messages().count(), 0);
        assert_eq!(frame.above_px, 0.0);
    }

    #[test]
    fn new_message_is_placed_into_the_already_held_bottom_window() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);

        let id = dm
            .push_message(CHAT, |id| item(id, "новое сообщение"))
            .expect("беседа есть");
        let frame = dm.begin_message_view(KEY, 2, 0.0, 500.0);
        assert_eq!(last_text(&frame).as_deref(), Some("новое сообщение"));
        assert_eq!(frame.messages().count(), MOCK_FIRST_PAGE + 1);
        assert_eq!(frame.messages().last().map(|m| m.id), Some(id));
    }

    #[test]
    fn pushed_ids_keep_the_chronological_order() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        let a = dm.push_message(CHAT, |id| item(id, "a")).expect("есть");
        let b = dm.push_message(CHAT, |id| item(id, "b")).expect("есть");
        assert!(a.as_uuid() < b.as_uuid());
        let master = dm.master_ref(CHAT).expect("есть");
        assert!(
            master
                .keys()
                .zip(master.keys().skip(1))
                .all(|(x, y)| x.as_uuid() < y.as_uuid())
        );
    }

    #[test]
    fn update_changes_master_and_the_window_that_holds_the_message() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        let id = dm.push_message(CHAT, |id| item(id, "до")).expect("есть");
        dm.begin_message_view(KEY, 2, 0.0, 500.0);

        assert!(dm.update_message(CHAT, id, |m| m.text = "после".into()));
        let frame = dm.begin_message_view(KEY, 3, 0.0, 500.0);
        assert_eq!(last_text(&frame).as_deref(), Some("после"));

        let master = dm.master_ref(CHAT).expect("есть");
        assert_eq!(master.get(&id).map(|m| m.text.as_str()), Some("после"));
        assert!(
            !dm.update_message(CHAT, MessageId::from_u128(1), |_| {}),
            "неизвестный id"
        );
    }

    #[test]
    fn update_does_not_touch_views_of_other_conversations() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        let other_key = (OTHER, 0);
        let before = last_text(&dm.begin_message_view(other_key, 1, 0.0, 500.0));
        let id = dm.push_message(CHAT, |id| item(id, "x")).expect("есть");
        dm.update_message(CHAT, id, |m| m.text = "y".into());
        let after = last_text(&dm.begin_message_view(other_key, 2, 0.0, 500.0));
        assert_eq!(before, after);
    }

    #[test]
    fn view_that_stopped_drawing_is_dropped_and_no_longer_notified() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        assert!(dm.message_view_store.has_view(KEY));

        dm.begin_message_view((OTHER, 0), 2, 0.0, 500.0);
        assert!(
            dm.message_view_store.has_view(KEY),
            "пропустила один кадр — ещё жива"
        );
        dm.begin_message_view((OTHER, 0), 3, 0.0, 500.0);
        assert!(
            !dm.message_view_store.has_view(KEY),
            "два кадра не рисовалась — отброшена"
        );
        assert!(dm.message_view_store.has_view((OTHER, 0)));

        assert!(dm.push_message(CHAT, |id| item(id, "z")).is_some());
        let frame = dm.begin_message_view(KEY, 4, 0.0, 500.0);
        assert_eq!(
            last_text(&frame).as_deref(),
            Some("z"),
            "новая вью собрана из главной копии"
        );
    }

    #[test]
    fn two_panes_of_the_same_chat_have_independent_windows() {
        let mut dm = DataManager::default();
        let (a, b) = ((CHAT, 0), (CHAT, 1));
        dm.begin_message_view(a, 1, 0.0, 500.0);
        dm.begin_message_view(b, 1, 0.0, 500.0);
        let id = dm.push_message(CHAT, |id| item(id, "обоим")).expect("есть");
        assert_eq!(
            last_text(&dm.begin_message_view(a, 2, 0.0, 500.0)).as_deref(),
            Some("обоим")
        );
        assert_eq!(
            last_text(&dm.begin_message_view(b, 2, 0.0, 500.0)).as_deref(),
            Some("обоим")
        );
        dm.update_message(CHAT, id, |m| m.text = "оба обновились".into());
        assert_eq!(
            last_text(&dm.begin_message_view(a, 3, 0.0, 500.0)).as_deref(),
            Some("оба обновились")
        );
        assert_eq!(
            last_text(&dm.begin_message_view(b, 3, 0.0, 500.0)).as_deref(),
            Some("оба обновились")
        );
    }

    #[test]
    fn older_page_arrives_after_latency_and_keeps_order() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        scroll_to_oldest(&mut dm, KEY);

        dm.begin_message_view(KEY, 2, 0.0, 500.0);
        assert!(dm.history_pending());
        dm.begin_message_view(KEY, 3, MOCK_LATENCY_SECS / 2.0, 500.0);
        assert_eq!(dm.message_count(CHAT), MOCK_FIRST_PAGE, "ещё не пришло");

        let frame = dm.begin_message_view(KEY, 4, MOCK_LATENCY_SECS + 0.01, 500.0);
        assert!(!dm.history_pending());
        assert_eq!(dm.message_count(CHAT), MOCK_FIRST_PAGE + MOCK_OLDER_PAGE);
        assert!(frame.messages().count() > 0);

        let master = dm.master_ref(CHAT).expect("есть");
        assert!(
            master
                .keys()
                .zip(master.keys().skip(1))
                .all(|(x, y)| x.as_uuid() < y.as_uuid())
        );
    }

    #[test]
    fn scrolling_up_loads_all_history_and_then_the_fake_padding_disappears() {
        let mut dm = DataManager::default();
        let mut now = 0.0;
        let mut frame_no = 1;
        let frame = dm.begin_message_view(KEY, frame_no, now, 500.0);
        assert!(frame.above_px > 0.0);
        for _ in 0..200 {
            if !dm.has_older_messages(CHAT) {
                break;
            }
            scroll_to_oldest(&mut dm, KEY);
            now += 1.0;
            frame_no += 1;
            dm.begin_message_view(KEY, frame_no, now, 500.0);
        }
        assert!(!dm.has_older_messages(CHAT));
        assert_eq!(dm.message_count(CHAT), MOCK_HISTORY_TOTAL);
        scroll_to_oldest(&mut dm, KEY);
        let frame = dm.begin_message_view(KEY, frame_no + 1, now + 1.0, 500.0);
        assert_eq!(frame.above_px, 0.0);
        assert!(frame.messages().count() > 0);
    }

    #[test]
    fn view_stays_on_the_anchor_message_when_history_is_prepended() {
        let mut dm = DataManager::default();
        dm.begin_message_view(KEY, 1, 0.0, 500.0);
        let anchor = {
            let master = dm.master_ref(CHAT).expect("есть");
            *master.iter().nth(10).expect("есть").0
        };
        dm.end_message_view(
            KEY,
            ViewReport {
                positions: vec![(anchor, 0.0, 100.0)],
                offset: 0.0,
                viewport_h: 300.0,
                content_h: 100_000.0,
                content_w: 480.0,
            },
        );
        dm.begin_message_view(KEY, 2, 0.0, 500.0);
        let frame = dm.begin_message_view(KEY, 3, 1.0, 500.0);
        assert_eq!(dm.message_count(CHAT), MOCK_FIRST_PAGE + MOCK_OLDER_PAGE);
        assert!(
            frame.messages().any(|m| m.id == anchor),
            "якорь остался в окнах"
        );
    }
}
