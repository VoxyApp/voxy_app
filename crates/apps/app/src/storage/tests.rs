use super::*;
use lib_protocol::identifiers::IdUuid;
use std::time::Duration;

const SCOPE: CacheScope = CacheScope {
    tenant: [1; 16],
    account: [2; 16],
};
const CHAT: ConversationId = ConversationId::Chat(7);
const OTHER_CHAT: ConversationId = ConversationId::Chat(8);

fn message(
    id: u128,
    sequence: i64,
    revision: i64,
    tombstone: bool,
    payload: &'static [u8],
) -> StoredMessage {
    StoredMessage {
        id: MessageId::from_u128(id),
        sequence: Sequence(sequence),
        revision: Revision(revision),
        tombstone: Tombstone(i64::from(tombstone)),
        payload_version: PayloadVersion(1),
        payload: Bytes::from_static(payload),
    }
}

async fn event(cache: &mut MessageCache) -> Event {
    tokio::time::timeout(Duration::from_secs(10), cache.recv())
        .await
        .unwrap()
        .unwrap()
}

async fn start(location: DatabaseLocation, scope: CacheScope) -> MessageCache {
    let mut cache = MessageCache::start(location, scope, 42, 8).unwrap();
    assert!(matches!(
        event(&mut cache).await,
        Event::Ready { session: 42 }
    ));
    cache
}

async fn execute(
    cache: &mut MessageCache,
    id: u64,
    command: Command,
) -> Result<Completion, StorageError> {
    cache.try_submit(Request { id, command }).unwrap();
    match event(cache).await {
        Event::Completed {
            session: 42,
            request_id,
            result,
        } => {
            assert_eq!(request_id, id);
            result
        }
        other => panic!("unexpected event: {other:?}"),
    }
}

async fn write(cache: &mut MessageCache, messages: Vec<StoredMessage>) {
    assert!(matches!(
        execute(
            cache,
            1,
            Command::Write {
                conversation: CHAT,
                messages
            }
        )
        .await
        .unwrap(),
        Completion::Written
    ));
}

async fn page(
    cache: &mut MessageCache,
    conversation: ConversationId,
    cursor: Option<Cursor>,
    limit: u16,
) -> Vec<StoredMessage> {
    match execute(
        cache,
        2,
        Command::Before {
            conversation,
            cursor,
            limit,
        },
    )
    .await
    .unwrap()
    {
        Completion::Page(messages) => messages,
        other => panic!("unexpected completion: {other:?}"),
    }
}

#[tokio::test]
async fn cursor_ties_are_exclusive_and_pages_ascending() {
    let mut cache = start(DatabaseLocation::Memory, SCOPE).await;
    write(
        &mut cache,
        vec![
            message(3, 5, 1, false, b"c"),
            message(1, 5, 1, false, b"a"),
            message(99, 4, 1, false, b"z"),
            message(2, 5, 1, false, b"b"),
        ],
    )
    .await;
    let newest = page(&mut cache, CHAT, None, 2).await;
    assert_eq!(
        newest.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![MessageId::from_u128(2), MessageId::from_u128(3)]
    );
    let older = page(
        &mut cache,
        CHAT,
        Some(Cursor {
            sequence: Sequence(5),
            id: MessageId::from_u128(2),
        }),
        2,
    )
    .await;
    assert_eq!(
        older.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![MessageId::from_u128(99), MessageId::from_u128(1)]
    );
    assert!(
        page(
            &mut cache,
            CHAT,
            Some(Cursor {
                sequence: Sequence(0),
                id: MessageId::from_u128(0)
            }),
            2
        )
        .await
        .is_empty()
    );
}

async fn page_after(
    cache: &mut MessageCache,
    conversation: ConversationId,
    cursor: Option<Cursor>,
    limit: u16,
) -> Vec<StoredMessage> {
    match execute(
        cache,
        3,
        Command::After {
            conversation,
            cursor,
            limit,
        },
    )
    .await
    .unwrap()
    {
        Completion::Page(messages) => messages,
        other => panic!("unexpected completion: {other:?}"),
    }
}

#[tokio::test]
async fn after_pages_are_ascending_and_exclusive_with_tie_breaking() {
    let mut cache = start(DatabaseLocation::Memory, SCOPE).await;
    write(
        &mut cache,
        vec![
            message(3, 5, 1, false, b"c"),
            message(1, 5, 1, false, b"a"),
            message(99, 4, 1, false, b"z"),
            message(2, 5, 1, false, b"b"),
            message(7, 6, 1, false, b"d"),
        ],
    )
    .await;
    let ids = |page: &[StoredMessage]| page.iter().map(|m| m.id).collect::<Vec<_>>();
    let id = MessageId::from_u128;
    // Без курсора — с самого старого, по возрастанию (sequence, id).
    let oldest = page_after(&mut cache, CHAT, None, 3).await;
    assert_eq!(ids(&oldest), vec![id(99), id(1), id(2)]);
    // Курсор исключается; при равном sequence порядок по id.
    let next = page_after(
        &mut cache,
        CHAT,
        Some(Cursor {
            sequence: Sequence(5),
            id: id(1),
        }),
        2,
    )
    .await;
    assert_eq!(ids(&next), vec![id(2), id(3)]);
    let tail = page_after(
        &mut cache,
        CHAT,
        Some(Cursor {
            sequence: Sequence(5),
            id: id(3),
        }),
        10,
    )
    .await;
    assert_eq!(ids(&tail), vec![id(7)]);
    // За самым новым — пусто.
    assert!(
        page_after(
            &mut cache,
            CHAT,
            Some(Cursor {
                sequence: Sequence(6),
                id: id(7),
            }),
            10,
        )
        .await
        .is_empty()
    );
    // Чужая беседа не видна.
    assert!(page_after(&mut cache, OTHER_CHAT, None, 10).await.is_empty());
}

#[tokio::test]
async fn after_limit_is_validated_like_before() {
    let mut cache = start(DatabaseLocation::Memory, SCOPE).await;
    for limit in [0, MAX_PAGE_MESSAGES + 1] {
        // Некорректный лимит отвергается при отправке, до обращения к базе.
        assert!(
            cache
                .try_submit(Request {
                    id: 4,
                    command: Command::After {
                        conversation: CHAT,
                        cursor: None,
                        limit,
                    },
                })
                .is_err(),
            "limit {limit}"
        );
    }
}

#[tokio::test]
async fn revisions_and_tombstones_do_not_resurrect() {
    let mut cache = start(DatabaseLocation::Memory, SCOPE).await;
    write(&mut cache, vec![message(1, 1, 3, false, b"new")]).await;
    write(&mut cache, vec![message(1, 1, 2, false, b"stale")]).await;
    assert_eq!(
        page(&mut cache, CHAT, None, 2).await[0].payload,
        &b"new"[..]
    );
    write(&mut cache, vec![message(1, 1, 3, true, b"")]).await;
    write(&mut cache, vec![message(1, 1, 4, false, b"resurrect")]).await;
    let rows = page(&mut cache, CHAT, None, 2).await;
    assert!(rows[0].tombstone.0 == 1);
    assert_eq!(rows[0].revision.0, 3);
}

#[tokio::test]
async fn duplicate_revision_conflicts_converge() {
    let mut cache = start(DatabaseLocation::Memory, SCOPE).await;
    write(
        &mut cache,
        vec![
            message(1, 1, 1, false, b"z"),
            message(1, 1, 1, false, b"a"),
            message(2, 1, 1, false, b"a"),
            message(2, 1, 1, false, b"z"),
        ],
    )
    .await;
    let rows = page(&mut cache, CHAT, None, 2).await;
    assert_eq!(rows[0].payload, rows[1].payload);
    assert_eq!(rows[0].payload, &b"z"[..]);
}

#[tokio::test]
async fn invalid_batch_is_atomic_and_oversize_retains_ownership() {
    let mut cache = start(DatabaseLocation::Memory, SCOPE).await;
    let mut invalid = message(2, 2, 1, false, b"bad");
    invalid.payload_version = PayloadVersion(0);
    let error = cache
        .try_submit(Request {
            id: 8,
            command: Command::Write {
                conversation: CHAT,
                messages: vec![message(1, 1, 1, false, b"good"), invalid],
            },
        })
        .unwrap_err();
    assert!(matches!(
        error,
        SubmitError::Invalid {
            request: Request { id: 8, .. },
            ..
        }
    ));
    assert!(page(&mut cache, CHAT, None, 2).await.is_empty());
    let mut large = message(1, 1, 1, false, b"");
    large.payload = vec![0; MAX_PAYLOAD_BYTES + 1].into();
    assert!(matches!(
        cache.try_submit(Request {
            id: 9,
            command: Command::Write {
                conversation: CHAT,
                messages: vec![large]
            }
        }),
        Err(SubmitError::Invalid { .. })
    ));
    let batch = (0..17)
        .map(|id| {
            let mut m = message(id, 1, 1, false, b"");
            m.payload = vec![0; MAX_PAYLOAD_BYTES].into();
            m
        })
        .collect();
    assert!(matches!(
        cache.try_submit(Request {
            id: 10,
            command: Command::Write {
                conversation: CHAT,
                messages: batch
            }
        }),
        Err(SubmitError::Invalid { .. })
    ));
}

#[tokio::test]
async fn invalid_tombstones_return_the_owned_batch_without_writing() {
    let mut cache = start(DatabaseLocation::Memory, SCOPE).await;
    for tombstone in [-1, 2, i64::MIN, i64::MAX] {
        let mut invalid = message(2, 2, 1, false, b"invalid");
        invalid.tombstone = Tombstone(tombstone);
        let messages = vec![message(1, 1, 1, false, b"valid"), invalid];
        let expected = messages.clone();
        match cache.try_submit(Request {
            id: 8,
            command: Command::Write {
                conversation: CHAT,
                messages,
            },
        }) {
            Err(SubmitError::Invalid {
                request:
                    Request {
                        id: 8,
                        command:
                            Command::Write {
                                conversation,
                                messages,
                            },
                    },
                error: StorageError::Invalid(_),
            }) => {
                assert_eq!(conversation, CHAT);
                assert_eq!(messages, expected);
            }
            other => panic!("unexpected submission result: {other:?}"),
        }
        assert!(page(&mut cache, CHAT, None, 2).await.is_empty());
    }
    execute(&mut cache, 3, Command::Shutdown).await.unwrap();
}

#[tokio::test]
async fn queue_full_and_closed_return_requests() {
    // Current-thread runtime cannot start the worker until this task yields.
    let mut cache = MessageCache::start(DatabaseLocation::Memory, SCOPE, 42, 1).unwrap();
    cache
        .try_submit(Request {
            id: 1,
            command: Command::Flush,
        })
        .unwrap();
    assert!(matches!(
        cache.try_submit(Request {
            id: 2,
            command: Command::Flush
        }),
        Err(SubmitError::Full(Request { id: 2, .. }))
    ));
    assert!(matches!(event(&mut cache).await, Event::Ready { .. }));
    assert!(matches!(
        event(&mut cache).await,
        Event::Completed { request_id: 1, .. }
    ));
    execute(&mut cache, 3, Command::Shutdown).await.unwrap();
    assert!(matches!(
        cache.try_submit(Request {
            id: 4,
            command: Command::Flush
        }),
        Err(SubmitError::Closed(Request { id: 4, .. }))
    ));
    assert!(matches!(cache.recv().await, Err(StorageError::Closed)));
}

struct TestFile(PathBuf);
impl TestFile {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("voxy-l2-{}.sqlite", MessageId::new_v4())))
    }
    fn location(&self) -> DatabaseLocation {
        DatabaseLocation::File(self.0.to_owned())
    }
}
impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
    }
}

#[tokio::test]
async fn persistence_scope_isolation_and_shutdown_flush() {
    let file = TestFile::new();
    let mut first = start(file.location(), SCOPE).await;
    first
        .try_submit(Request {
            id: 1,
            command: Command::Write {
                conversation: CHAT,
                messages: vec![message(1, 1, 1, false, b"tenant one")],
            },
        })
        .unwrap();
    first
        .try_submit(Request {
            id: 2,
            command: Command::Flush,
        })
        .unwrap();
    first
        .try_submit(Request {
            id: 3,
            command: Command::Shutdown,
        })
        .unwrap();
    for id in 1..=3 {
        assert!(
            matches!(event(&mut first).await, Event::Completed { request_id, result: Ok(_), .. } if request_id == id)
        );
    }
    for scope in [
        CacheScope {
            tenant: [3; 16],
            ..SCOPE
        },
        CacheScope {
            account: [4; 16],
            ..SCOPE
        },
    ] {
        let mut other = start(file.location(), scope).await;
        assert!(page(&mut other, CHAT, None, 2).await.is_empty());
        write(&mut other, vec![message(1, 1, 9, false, b"other scope")]).await;
        execute(&mut other, 3, Command::Shutdown).await.unwrap();
    }
    let mut reopened = start(file.location(), SCOPE).await;
    assert_eq!(
        page(&mut reopened, CHAT, None, 2).await[0].payload,
        &b"tenant one"[..]
    );
    for conversation in [
        ConversationId::Channel {
            server_id: 7,
            channel_id: 7,
        },
        ConversationId::Channel {
            server_id: 8,
            channel_id: 7,
        },
        ConversationId::Chat(8),
    ] {
        assert!(page(&mut reopened, conversation, None, 2).await.is_empty());
    }
    execute(&mut reopened, 3, Command::Shutdown).await.unwrap();
}

#[tokio::test]
async fn startup_failure_is_explicit_and_closes_commands() {
    let file = TestFile::new();
    let mut cache = MessageCache::start(
        DatabaseLocation::File(file.0.join("missing").join("cache.sqlite")),
        SCOPE,
        42,
        1,
    )
    .unwrap();
    assert!(matches!(
        event(&mut cache).await,
        Event::Failed {
            session: 42,
            error: StorageError::Database(_)
        }
    ));
    assert!(matches!(
        cache.try_submit(Request {
            id: 7,
            command: Command::Flush
        }),
        Err(SubmitError::Closed(Request { id: 7, .. }))
    ));
}
