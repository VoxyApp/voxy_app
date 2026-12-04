use super::*;
use crate::message_server::Cursor;
use crate::message_server::native::FakeMessageServer;
use crate::storage::{CacheScope, DatabaseLocation};
use lib_protocol::identifiers::{IdUuid, MessageId};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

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

// Queue-only fixture isolates Crossfire ownership and shutdown from SQLite.
fn queue_runtime() -> MessageRuntime {
    let (requests, receiver) = spsc::bounded_async::<Before>(QUEUE_CAPACITY);
    let (sender, events) = spsc::bounded_async(1);
    let worker = tokio::spawn(async move {
        while let Ok(request) = receiver.recv().await {
            sender
                .send(RuntimeEvent {
                    request,
                    result: Ok(Page {
                        messages: Vec::new(),
                        has_older: false,
                    }),
                })
                .await
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    });
    MessageRuntime {
        requests: Some(requests),
        events,
        pending: HashSet::new(),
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
        Err(SubmitError::Full(rejected))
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
        Err(SubmitError::Closed(request))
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
    for sequence in [
        i64::MIN,
        0,
        crate::message_server::LATEST_SEQUENCE + 2,
        i64::MAX,
    ] {
        let request = Before {
            conversation: ConversationId::Chat(1),
            cursor: Some(Cursor {
                sequence,
                id: MessageId::nil(),
            }),
        };
        assert_eq!(
            load(&mut client, &mut Offline, request).await.unwrap_err(),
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
        load(&mut cache, &mut Offline, request).await.unwrap_err(),
        "server offline"
    );
    cache.shutdown().await.unwrap();
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn complete_cache_does_not_call_offline_server() {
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
    let first = load(&mut client, &mut server, request).await.unwrap();
    assert_eq!(
        payload(&load(&mut client, &mut Offline, request).await.unwrap()),
        payload(&first)
    );
    client.shutdown().await.unwrap();
    server.shutdown().await.unwrap();
}
