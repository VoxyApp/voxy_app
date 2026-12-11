use super::*;
use crate::message_server::Cursor;
use crate::message_server::native::FakeMessageServer;
use crate::storage::{CacheScope, DatabaseLocation};
use lib_protocol::identifiers::{IdUuid, MessageId};
use rustc_hash::FxHashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn observer_identity(n: u32) -> lib_protocol::Identity {
    lib_protocol::Identity(lib_protocol::Ssrc(n), lib_protocol::Slot(0))
}

async fn observed_runtime() -> MessageRuntime {
    let client = MessageCache::start(DatabaseLocation::Memory, scope(), 1, 2).unwrap();
    let server = FakeMessageServer::ready(
        MessageCache::start(DatabaseLocation::Memory, scope(), 2, 2).unwrap(),
    )
    .await
    .unwrap();
    MessageRuntime::start(client, server, || {}).unwrap()
}

#[tokio::test]
async fn observers_share_references_for_delivery_and_history_only_after_ui_drain() {
    let mut runtime = observed_runtime().await;
    let first = runtime.subscribe(observer_identity(1));
    let second = runtime.subscribe(observer_identity(2));
    let request = send_request();
    runtime.send_message(request.clone()).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    assert_eq!(first.try_recv().unwrap_err(), TryRecvError::Empty);
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Persisted { .. }
    ));
    let a = first.try_recv().unwrap();
    let b = second.try_recv().unwrap();
    assert!(Arc::ptr_eq(&a.0, &b.0));
    assert!(matches!(&*a.0, Notification::Persisted { nonce, .. } if *nonce == request.nonce));
    let DeliveryEvent::Accepted(ack) = delivery_event(&mut runtime).await else {
        panic!("expected ACK")
    };
    let a = first.try_recv().unwrap();
    let b = second.try_recv().unwrap();
    assert!(Arc::ptr_eq(&a.0, &b.0));
    assert!(matches!(&*a.0, Notification::Accepted { message, .. }
        if message.id == ack.message.message.id && message.revision == ack.message.revision));

    let history = Before {
        conversation: request.conversation,
        cursor: None,
    };
    runtime.request(history).unwrap();
    let page = event(&mut runtime).await.result.unwrap();
    let a = first.try_recv().unwrap();
    let b = second.try_recv().unwrap();
    assert!(Arc::ptr_eq(&a.0, &b.0));
    assert!(
        matches!(&*a.0, Notification::History { request, result: Ok(window) }
        if *request == HistoryRequest::from(history) && window.count == page.messages.len())
    );

    let mut conflict = request;
    conflict.message.text.push('!');
    runtime.send_message(conflict).unwrap();
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Persisted { .. }
    ));
    first.try_recv().unwrap();
    second.try_recv().unwrap();
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Failed { .. }
    ));
    let a = first.try_recv().unwrap();
    let b = second.try_recv().unwrap();
    assert!(Arc::ptr_eq(&a.0, &b.0));
    assert!(matches!(&*a.0, Notification::Failed { .. }));
    assert!(runtime.unsubscribe(observer_identity(1)));
    assert_eq!(first.try_recv().unwrap_err(), TryRecvError::Disconnected);
    runtime.shutdown().await.unwrap();
}

#[tokio::test]
async fn slow_observer_disconnects_without_blocking_history_or_delivery_ack() {
    use lib_bus::BusKind;
    let mut runtime = observed_runtime().await;
    let slow = runtime.subscribe(observer_identity(1));
    let fast = runtime.subscribe(observer_identity(2));
    let request = Before {
        conversation: ConversationId::Chat(88),
        cursor: None,
    };
    for _ in 0..=RuntimeNotification::CHANNEL_CAPACITY {
        runtime.request(request).unwrap();
        assert!(event(&mut runtime).await.result.is_ok());
        assert!(matches!(
            &*fast.try_recv().unwrap().0,
            Notification::History { .. }
        ));
    }
    for _ in 0..RuntimeNotification::CHANNEL_CAPACITY {
        slow.try_recv().unwrap();
    }
    assert_eq!(slow.try_recv().unwrap_err(), TryRecvError::Disconnected);
    runtime.send_message(send_request()).unwrap();
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Persisted { .. }
    ));
    assert!(matches!(
        &*fast.try_recv().unwrap().0,
        Notification::Persisted { .. }
    ));
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Accepted(_)
    ));
    assert!(matches!(
        &*fast.try_recv().unwrap().0,
        Notification::Accepted { .. }
    ));
    // Explicit recovery: reload authoritative history before creating a fresh subscription.
    runtime.request(request).unwrap();
    assert!(event(&mut runtime).await.result.is_ok());
    fast.try_recv().unwrap();
    let recovered = runtime.subscribe(observer_identity(1));
    assert_eq!(recovered.try_recv().unwrap_err(), TryRecvError::Empty);
    assert!(runtime.unsubscribe(observer_identity(1)));
    assert_eq!(
        recovered.try_recv().unwrap_err(),
        TryRecvError::Disconnected
    );
    runtime.shutdown().await.unwrap();
}

fn scope() -> CacheScope {
    CacheScope {
        tenant: [5; 16],
        account: [7; 16],
    }
}
fn cache(path: &PathBuf, session: u64) -> MessageCache {
    MessageCache::start(DatabaseLocation::File(path.to_owned()), scope(), session, 2).unwrap()
}
async fn event(runtime: &mut MessageRuntime) -> RuntimeEvent {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if let Some(event) = runtime.try_recv().unwrap() {
                break event;
            }
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap()
}
async fn delivery_event(runtime: &mut MessageRuntime) -> DeliveryEvent {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if let Some(event) = runtime.try_recv_delivery().unwrap() {
                break event;
            }
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap()
}

fn send_request() -> SendMessage {
    SendMessage {
        conversation: ConversationId::Chat(88),
        nonce: MessageId::new_v4(),
        message: crate::message_server::domain::ChatMessageItem {
            id: MessageId::new_v4(),
            author: "You".into(),
            is_own: true,
            text: "Durable hello".into(),
            timestamp: "12:00".into(),
            attachment: None,
            reactions: Vec::new(),
            rev: 0,
        },
    }
}

fn payload(page: &Page) -> Vec<u8> {
    serde_json::to_vec(&page.messages).unwrap()
}

#[tokio::test]
async fn persistent_history_reopens_and_reset_client_fetches_identical_payloads() {
    let root = std::env::temp_dir().join(format!("voxy-slice-{}", MessageId::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let server_path = root.join("server.sqlite");
    let client_path = root.join("client.sqlite");
    let reset_path = root.join("reset-client.sqlite");
    let conversation = ConversationId::Channel {
        server_id: 91,
        channel_id: 4,
    };
    let request = Before {
        conversation,
        cursor: None,
    };
    let wake_count = Arc::new(AtomicUsize::new(0));
    let wake = Arc::clone(&wake_count);
    let server = FakeMessageServer::ready(cache(&server_path, 1))
        .await
        .unwrap();
    let mut runtime = MessageRuntime::start(cache(&client_path, 2), server, move || {
        wake.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    for _ in 0..10 {
        runtime.request(request).unwrap();
    }
    let first = event(&mut runtime).await.result.unwrap();
    assert_eq!(first.messages.len(), 60);
    assert_eq!(first.messages[0].sequence, 999_941);
    assert_eq!(first.messages[59].sequence, 1_000_000);
    assert!(runtime.try_recv().unwrap().is_none());
    let original = payload(&first);
    let cursor = Some(Cursor {
        sequence: first.messages[0].sequence,
        id: first.messages[0].message.id,
    });
    runtime
        .request(Before {
            conversation,
            cursor,
        })
        .unwrap();
    let older = event(&mut runtime).await.result.unwrap();
    assert_eq!(older.messages.last().unwrap().sequence, 999_940);
    assert!(
        older
            .messages
            .iter()
            .all(|m| !first.messages.iter().any(|n| m.message.id == n.message.id))
    );
    assert!(wake_count.load(Ordering::SeqCst) >= 2);
    runtime.shutdown().await.unwrap();

    // Both database handles reopen; L2 alone can serve an identical latest window.
    let server = FakeMessageServer::ready(cache(&server_path, 3))
        .await
        .unwrap();
    let mut runtime = MessageRuntime::start(cache(&client_path, 4), server, || {}).unwrap();
    runtime.request(request).unwrap();
    assert_eq!(
        payload(&event(&mut runtime).await.result.unwrap()),
        original
    );
    runtime.shutdown().await.unwrap();

    // Empty/reset L2 fetches the exact persisted server bytes, not regenerated content.
    let server = FakeMessageServer::ready(cache(&server_path, 5))
        .await
        .unwrap();
    let mut runtime = MessageRuntime::start(cache(&reset_path, 6), server, || {}).unwrap();
    runtime.request(request).unwrap();
    assert_eq!(
        payload(&event(&mut runtime).await.result.unwrap()),
        original
    );
    runtime
        .request(Before {
            conversation,
            cursor,
        })
        .unwrap();
    assert_eq!(
        payload(&event(&mut runtime).await.result.unwrap()),
        payload(&older)
    );
    runtime.shutdown().await.unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn send_deduplicates_after_reopen_rejects_conflict_and_discovers_latest() {
    let root = std::env::temp_dir().join(format!("voxy-send-{}", MessageId::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let server_path = root.join("server.sqlite");
    let client_path = root.join("client.sqlite");
    let request = send_request();
    let mut server = FakeMessageServer::ready(cache(&server_path, 1))
        .await
        .unwrap();
    // The first acknowledgement is deliberately lost before the client sees it.
    let accepted = server.send(request.clone()).await.unwrap();
    assert_ne!(accepted.message.message.id, request.message.id);
    assert_eq!(accepted.message.sequence, 1_000_001);
    server.shutdown().await.unwrap();
    let mut server = FakeMessageServer::ready(cache(&server_path, 2))
        .await
        .unwrap();
    let duplicate = server.send(request.clone()).await.unwrap();
    assert_eq!(
        serde_json::to_vec(&accepted).unwrap(),
        serde_json::to_vec(&duplicate).unwrap()
    );
    let mut conflict = request.clone();
    conflict.message.text.push('!');
    assert!(
        server
            .send(conflict)
            .await
            .unwrap_err()
            .contains("conflicting")
    );
    let mut another = request.clone();
    another.nonce = MessageId::new_v4();
    let second = server.send(another).await.unwrap();
    assert_eq!(second.message.sequence, 1_000_002);
    assert_ne!(second.message.message.id, accepted.message.message.id);
    let mut runtime = MessageRuntime::start(cache(&client_path, 3), server, || {}).unwrap();
    runtime.send_message(request.clone()).unwrap();
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Persisted { .. }
    ));
    let DeliveryEvent::Accepted(ack) = delivery_event(&mut runtime).await else {
        panic!("expected accepted");
    };
    assert_eq!(ack.message.message.id, accepted.message.message.id);
    runtime
        .request(Before {
            conversation: request.conversation,
            cursor: None,
        })
        .unwrap();
    let latest = event(&mut runtime).await.result.unwrap();
    assert_eq!(latest.messages.last().unwrap().sequence, 1_000_002);
    runtime.shutdown().await.unwrap();
    let mut client = Cache::ready(cache(&client_path, 4)).await.unwrap();
    assert!(client.pending(0).await.unwrap().is_empty());
    client.shutdown().await.unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn failed_send_survives_restart_restores_and_retries_same_nonce() {
    let root = std::env::temp_dir().join(format!("voxy-recover-{}", MessageId::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let client_path = root.join("client.sqlite");
    let server_path = root.join("server.sqlite");
    let request = send_request();
    let mut runtime = MessageRuntime::start(cache(&client_path, 1), Offline, || {}).unwrap();
    runtime.send_message(request.clone()).unwrap();
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Persisted { .. }
    ));
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Failed { .. }
    ));
    runtime.shutdown().await.unwrap();
    let server = FakeMessageServer::ready(cache(&server_path, 2))
        .await
        .unwrap();
    let mut runtime = MessageRuntime::start(cache(&client_path, 3), server, || {}).unwrap();
    let DeliveryEvent::Restored(pending) = delivery_event(&mut runtime).await else {
        panic!("expected restoration");
    };
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].request.nonce, request.nonce);
    assert!(pending[0].error.is_some());
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Persisted { .. }
    ));
    let DeliveryEvent::Accepted(ack) = delivery_event(&mut runtime).await else {
        panic!("expected acceptance");
    };
    assert_eq!(ack.nonce, request.nonce);
    runtime.shutdown().await.unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

struct LostAck {
    inner: FakeMessageServer,
    accepted: Arc<std::sync::Mutex<Option<SendAck>>>,
}

impl MessageServer for LostAck {
    async fn send(&mut self, request: SendMessage) -> Result<SendAck, String> {
        let ack = self.inner.send(request).await?;
        let mut accepted = self.accepted.lock().unwrap();
        if accepted.is_none() {
            *accepted = Some(ack);
            Err("connection lost after acceptance".into())
        } else {
            Ok(ack)
        }
    }
    async fn before(&mut self, request: Before) -> Result<Page, String> {
        self.inner.before(request).await
    }
    async fn shutdown(&mut self) -> Result<(), String> {
        self.inner.shutdown().await
    }
}

#[tokio::test]
async fn lost_ack_is_retryable_without_creating_a_second_server_message() {
    let root = std::env::temp_dir().join(format!("voxy-lost-ack-{}", MessageId::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let client_path = root.join("client.sqlite");
    let accepted = Arc::new(std::sync::Mutex::new(None));
    let server = LostAck {
        inner: FakeMessageServer::ready(cache(&root.join("server.sqlite"), 1))
            .await
            .unwrap(),
        accepted: Arc::clone(&accepted),
    };
    let mut runtime = MessageRuntime::start(cache(&client_path, 2), server, || {}).unwrap();
    let request = send_request();
    runtime.send_message(request.clone()).unwrap();
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Persisted { .. }
    ));
    let DeliveryEvent::Failed { error, nonce, .. } = delivery_event(&mut runtime).await else {
        panic!("expected lost ack failure");
    };
    assert!(error.contains("connection lost"));
    assert_eq!(nonce, request.nonce);
    runtime.retry_message(request.clone()).unwrap();
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Persisted { .. }
    ));
    let DeliveryEvent::Accepted(ack) = delivery_event(&mut runtime).await else {
        panic!("expected acceptance");
    };
    assert_eq!(
        serde_json::to_vec(&ack).unwrap(),
        serde_json::to_vec(accepted.lock().unwrap().as_ref().unwrap()).unwrap()
    );
    runtime.shutdown().await.unwrap();
    let mut client = Cache::ready(cache(&client_path, 3)).await.unwrap();
    assert!(client.pending(0).await.unwrap().is_empty());
    client.shutdown().await.unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

struct HangingSend;
impl MessageServer for HangingSend {
    async fn send(&mut self, _: SendMessage) -> Result<SendAck, String> {
        std::future::pending().await
    }
    async fn before(&mut self, _: Before) -> Result<Page, String> {
        Err("offline".into())
    }
}

#[tokio::test]
async fn send_timeout_reports_failure_and_leaves_durable_retry() {
    let mut client = Ok(Cache::ready(
        MessageCache::start(DatabaseLocation::Memory, scope(), 1, 2).unwrap(),
    )
    .await
    .unwrap());
    let (mut sender, receiver) = spsc::bounded_async(2);
    let request = send_request();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    tokio::time::timeout(
        SERVER_TIMEOUT + std::time::Duration::from_secs(3),
        deliver(
            &mut client,
            &mut HangingSend,
            request.clone(),
            &mut sender,
            &wake,
        ),
    )
    .await
    .unwrap();
    assert!(matches!(
        receiver.recv().await.unwrap(),
        DeliveryEvent::Persisted { .. }
    ));
    assert!(
        matches!(receiver.recv().await.unwrap(), DeliveryEvent::Failed { error, .. } if error.contains("timed out"))
    );
    let client = client.as_mut().unwrap();
    let pending = client.pending(0).await.unwrap();
    assert_eq!(pending[0].1.request.nonce, request.nonce);
    assert!(pending[0].1.error.as_deref().unwrap().contains("timed out"));
    client.shutdown().await.unwrap();
}

struct MalformedAck;
impl MessageServer for MalformedAck {
    async fn send(&mut self, request: SendMessage) -> Result<SendAck, String> {
        let mut message = request.message;
        message.text.push_str(" corrupted");
        message.id = MessageId::new_v4();
        Ok(SendAck {
            conversation: request.conversation,
            nonce: request.nonce,
            message: crate::message_server::MessageDto {
                nonce: Some(request.nonce),
                version: crate::message_server::PAYLOAD_VERSION,
                sequence: 1_000_001,
                revision: 1,
                message,
            },
        })
    }
    async fn before(&mut self, _: Before) -> Result<Page, String> {
        Err("offline".into())
    }
}

#[tokio::test]
async fn malformed_ack_preserves_pending_and_does_not_promote() {
    let root = std::env::temp_dir().join(format!("voxy-bad-ack-{}", MessageId::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("client.sqlite");
    let mut runtime = MessageRuntime::start(cache(&path, 1), MalformedAck, || {}).unwrap();
    let request = send_request();
    runtime.send_message(request.clone()).unwrap();
    assert!(matches!(
        delivery_event(&mut runtime).await,
        DeliveryEvent::Persisted { .. }
    ));
    assert!(
        matches!(delivery_event(&mut runtime).await, DeliveryEvent::Failed { error, .. } if error.contains("content mismatch"))
    );
    runtime.shutdown().await.unwrap();
    let mut client = Cache::ready(cache(&path, 2)).await.unwrap();
    let pending = client.pending(0).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].1.request.nonce, request.nonce);
    assert!(pending[0].1.error.is_some());
    assert!(
        client
            .before(request.conversation, None)
            .await
            .unwrap()
            .is_empty()
    );
    client.shutdown().await.unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn shutdown_drains_delivery_backpressure_and_history_concurrently() {
    let mut runtime = MessageRuntime::start(
        MessageCache::start(DatabaseLocation::Memory, scope(), 1, 2).unwrap(),
        Offline,
        || {},
    )
    .unwrap();
    // Each send produces two delivery events, exceeding the result queue capacity.
    for _ in 0..QUEUE_CAPACITY {
        runtime.send_message(send_request()).unwrap();
    }
    for id in 0..QUEUE_CAPACITY as u64 {
        runtime
            .request(Before {
                conversation: ConversationId::Chat(id),
                cursor: None,
            })
            .unwrap();
    }
    tokio::time::timeout(std::time::Duration::from_secs(10), runtime.shutdown())
        .await
        .unwrap()
        .unwrap();
}

// Queue-only fixture isolates Crossfire ownership and shutdown from SQLite.
fn queue_runtime() -> MessageRuntime {
    let (requests, receiver) = spsc::bounded_async::<HistoryRequest>(QUEUE_CAPACITY);
    let (sender, events) = spsc::bounded_async(1);
    let worker = tokio::spawn(async move {
        while let Ok(request) = receiver.recv().await {
            sender
                .send(RuntimeEvent {
                    request,
                    result: Ok(Page {
                        messages: Vec::new(),
                        has_older: false,
                        has_newer: false,
                    }),
                })
                .await
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    });
    let (sends, _) = spsc::bounded_async(1);
    let (_, delivery) = spsc::bounded_async(1);
    MessageRuntime {
        observers: LocalBus::new().unwrap(),
        sends: Some(sends),
        delivery,
        requests: Some(requests),
        events,
        pending: FxHashSet::default(),
        worker,
        wake: Wake(Arc::new(|| {})),
    }
}

#[tokio::test]
async fn crossfire_full_preserves_request_and_does_not_deduplicate_rejected_work() {
    let mut runtime = queue_runtime();
    // Current-thread runtime: no await before filling, so worker cannot consume yet.
    for id in 0..QUEUE_CAPACITY as u64 {
        runtime
            .try_request(Before {
                conversation: ConversationId::Chat(id),
                cursor: None,
            })
            .unwrap();
    }
    let rejected = Before {
        conversation: ConversationId::Chat(999),
        cursor: None,
    };
    assert_eq!(
        runtime.try_request(rejected),
        Err(SubmitError::Full(rejected.into()))
    );
    assert!(!runtime.is_pending(rejected.conversation));
    event(&mut runtime).await;
    runtime.try_request(rejected).unwrap();
    assert!(runtime.is_pending(rejected.conversation));
    // Event capacity is one: shutdown must drain while joining the blocked sender.
    tokio::time::timeout(std::time::Duration::from_secs(5), runtime.shutdown())
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn crossfire_closed_preserves_request_and_surfaces_event_disconnect() {
    let mut runtime = queue_runtime();
    runtime.worker.abort();
    while !runtime.worker.is_finished() {
        tokio::task::yield_now().await;
    }
    let request = Before {
        conversation: ConversationId::Chat(1),
        cursor: None,
    };
    assert_eq!(
        runtime.try_request(request),
        Err(SubmitError::Closed(request.into()))
    );
    assert!(!runtime.is_pending(request.conversation));
    assert_eq!(runtime.try_recv().unwrap_err(), "message runtime closed");
    assert!(runtime.shutdown().await.is_err());
}

#[tokio::test]
async fn serialized_payload_roundtrips_and_rejects_envelope_mismatches() {
    let mut server = FakeMessageServer::ready(
        MessageCache::start(DatabaseLocation::Memory, scope(), 1, 2).unwrap(),
    )
    .await
    .unwrap();
    let page = server
        .before(Before {
            conversation: ConversationId::Chat(1),
            cursor: None,
        })
        .await
        .unwrap();
    let dto = &page.messages[0];
    let row = encode(dto).unwrap();
    assert_eq!(
        serde_json::to_vec(&decode(row.clone()).unwrap()).unwrap(),
        serde_json::to_vec(dto).unwrap()
    );
    let mut wrong_id = row.clone();
    wrong_id.id = MessageId::new_v4();
    assert!(decode(wrong_id).is_err());
    let mut wrong_sequence = row.clone();
    wrong_sequence.sequence.0 += 1;
    assert!(decode(wrong_sequence).is_err());
    let mut wrong_revision = row.clone();
    wrong_revision.revision.0 += 1;
    assert!(decode(wrong_revision).is_err());
    let mut wrong_version = row.clone();
    wrong_version.payload_version.0 += 1;
    assert!(decode(wrong_version).is_err());
    let mut tombstone = row.clone();
    tombstone.tombstone.0 = 1;
    assert!(decode(tombstone).is_err());
    let mut invalid_json = row;
    invalid_json.payload = b"not JSON".to_vec().into();
    assert!(decode(invalid_json).is_err());
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn extreme_cursors_are_rejected_before_cache_or_arithmetic() {
    let mut client =
        Cache::ready(MessageCache::start(DatabaseLocation::Memory, scope(), 1, 2).unwrap())
            .await
            .unwrap();
    for sequence in [i64::MIN, 0] {
        let request = Before {
            conversation: ConversationId::Chat(1),
            cursor: Some(Cursor {
                sequence,
                id: MessageId::nil(),
            }),
        };
        assert_eq!(
            load(&mut client, &mut Offline, request.into())
                .await
                .unwrap_err(),
            "cursor outside fake server history"
        );
    }
    client.shutdown().await.unwrap();
}

#[derive(Debug)]
struct Offline;
impl MessageServer for Offline {
    async fn before(&mut self, _: Before) -> Result<Page, String> {
        Err("server offline".into())
    }
}

#[tokio::test]
async fn partial_client_window_requires_server_and_preserves_error() {
    let handle = MessageCache::start(DatabaseLocation::Memory, scope(), 1, 1).unwrap();
    let mut cache = Cache::ready(handle).await.unwrap();
    let mut server = FakeMessageServer::ready(
        MessageCache::start(DatabaseLocation::Memory, scope(), 2, 1).unwrap(),
    )
    .await
    .unwrap();
    let request = Before {
        conversation: ConversationId::Chat(1),
        cursor: None,
    };
    let mut page = server.before(request).await.unwrap();
    page.messages.remove(30);
    cache
        .write(
            request.conversation,
            page.messages
                .iter()
                .map(encode)
                .collect::<Result<Vec<_>, _>>()
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        load(&mut cache, &mut Offline, request.into())
            .await
            .unwrap_err(),
        "server offline"
    );
    cache.shutdown().await.unwrap();
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn complete_cached_latest_revalidates_but_remains_available_offline() {
    let mut server = FakeMessageServer::ready(
        MessageCache::start(DatabaseLocation::Memory, scope(), 1, 2).unwrap(),
    )
    .await
    .unwrap();
    let mut client =
        Cache::ready(MessageCache::start(DatabaseLocation::Memory, scope(), 2, 2).unwrap())
            .await
            .unwrap();
    let request = Before {
        conversation: ConversationId::Chat(5),
        cursor: None,
    };
    let first = load(&mut client, &mut server, request.into())
        .await
        .unwrap();
    assert_eq!(
        payload(
            &load(&mut client, &mut Offline, request.into())
                .await
                .unwrap()
        ),
        payload(&first)
    );
    let mut outbound = send_request();
    outbound.conversation = request.conversation;
    let ack = server.send(outbound).await.unwrap();
    let refreshed = load(&mut client, &mut server, request.into())
        .await
        .unwrap();
    assert_eq!(
        refreshed.messages.last().unwrap().message.id,
        ack.message.message.id
    );
    assert_eq!(refreshed.messages.last().unwrap().sequence, 1_000_001);
    assert_eq!(
        payload(
            &load(&mut client, &mut Offline, request.into())
                .await
                .unwrap()
        ),
        payload(&refreshed)
    );
    let cursor_request = Before {
        conversation: request.conversation,
        cursor: Some(Cursor {
            sequence: 1_000_002,
            id: MessageId::nil(),
        }),
    };
    assert_eq!(
        payload(
            &load(&mut client, &mut Offline, cursor_request.into())
                .await
                .unwrap()
        ),
        payload(&refreshed)
    );
    client.shutdown().await.unwrap();
    server.shutdown().await.unwrap();
}
