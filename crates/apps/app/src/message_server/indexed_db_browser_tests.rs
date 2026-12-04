//! Real-browser tests of the Rust backend, not the legacy JavaScript implementation.
use super::super::super::{Before, ConversationId, Cursor, MessageDto, domain::ChatMessageItem};
use super::*;
use lib_protocol::identifiers::MessageId;
use lib_utils::test::tokio_target_test;
use std::{future::Future, pin::pin, task::Poll};

wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

// JS is fixture/fault injection only. Every operation under test calls Rust Database.
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = r#"
export async function seedV1(name, value) {
  const db = await new Promise((resolve, reject) => {
    const r = indexedDB.open(name, 1);
    r.onupgradeneeded = () => r.result.createObjectStore('messages', {keyPath: ['scope', 'sequence']});
    r.onsuccess = () => resolve(r.result); r.onerror = () => reject(r.error);
  });
  try { await rawPut(db, 'messages', value); } finally { db.close(); }
}
export function rawPut(db, store, value) {
  return new Promise((resolve, reject) => {
    const tx = db.transaction(store, 'readwrite');
    tx.oncomplete = () => resolve(); tx.onabort = () => reject(tx.error);
    tx.objectStore(store).put(value);
  });
}
export function abortNextMessagePut() {
  const original = IDBObjectStore.prototype.put;
  IDBObjectStore.prototype.put = function(...args) {
    if (this.name !== 'messages') return original.apply(this, args);
    IDBObjectStore.prototype.put = original;
    const request = original.apply(this, args);
    // Abort after request success, when both promotion operations have been queued.
    request.addEventListener('success', () => this.transaction.abort(), {once: true});
    return request;
  };
}
export function deleteFixture(name) {
  return new Promise((resolve, reject) => {
    const r = indexedDB.deleteDatabase(name);
    r.onsuccess = () => resolve(); r.onerror = () => reject(r.error);
    r.onblocked = () => reject(new Error('test cleanup blocked: ' + name));
  });
}
"#)]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(catch, js_name = seedV1)]
    async fn seed_v1(name: &str, value: JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen::prelude::wasm_bindgen(catch, js_name = rawPut)]
    async fn raw_put(db: &IdbDatabase, store: &str, value: JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = abortNextMessagePut)]
    fn abort_next_message_put();
    #[wasm_bindgen::prelude::wasm_bindgen(catch, js_name = deleteFixture)]
    async fn delete_fixture(name: &str) -> Result<JsValue, JsValue>;
}

const SCOPE: &str = "chat:18446744073709551615";
const NONCE: &str = "00000000-0000-4000-8000-000000000001";
fn id() -> MessageId {
    serde_json::from_value(serde_json::Value::String(NONCE.into())).unwrap()
}
fn name(label: &str) -> String {
    format!(
        "voxy.rust-browser.{label}.{}.{}",
        js_sys::Date::now(),
        js_sys::Math::random()
    )
}
fn row(sequence: i64, payload: &str) -> Row {
    Row {
        sequence,
        id: id(),
        revision: 1,
        version: 1,
        tombstone: 0,
        payload: payload.into(),
    }
}
fn pending(account: &str, scope: &str, nonce: &str, payload: &str) -> PendingRow {
    PendingRow {
        account: account.into(),
        scope: scope.into(),
        nonce: nonce.into(),
        payload: payload.into(),
        error: None,
    }
}
fn message(text: &str) -> ChatMessageItem {
    ChatMessageItem {
        id: id(),
        author: "browser fixture".into(),
        is_own: true,
        text: text.into(),
        timestamp: "12:34".into(),
        attachment: None,
        reactions: Vec::new(),
    }
}
async fn cleanup(name: &str, db: Database) {
    drop(db);
    delete_fixture(name).await.unwrap();
}
// Poll both futures before awaiting either, exercising separate overlapping IDB transactions.
async fn together<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output) {
    let (mut a, mut b) = (pin!(a), pin!(b));
    let (mut left, mut right) = (None, None);
    std::future::poll_fn(move |cx| {
        if left.is_none()
            && let Poll::Ready(value) = a.as_mut().poll(cx)
        {
            left = Some(value);
        }
        if right.is_none()
            && let Poll::Ready(value) = b.as_mut().poll(cx)
        {
            right = Some(value);
        }
        if left.is_some() && right.is_some() {
            Poll::Ready((left.take().unwrap(), right.take().unwrap()))
        } else {
            Poll::Pending
        }
    })
    .await
}

#[tokio_target_test]
async fn v1_upgrade_preserves_history_and_adds_v2_stores() {
    let name = name("migration");
    seed_v1(
        &name,
        encode(&StoredRow {
            scope: SCOPE.into(),
            row: row(10, "v1 history"),
        })
        .unwrap(),
    )
    .await
    .unwrap();
    let db = Database::open(&name, false).await.unwrap();
    assert_eq!(db.db.version(), 2.0);
    assert_eq!(
        db.read(SCOPE, 1, 11).await.unwrap()[0].payload,
        "v1 history"
    );
    db.put_pending(pending("alice", SCOPE, NONCE, "durable"))
        .await
        .unwrap();
    let ack = db
        .send(SCOPE, NONCE, "body".into(), message("sent"))
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_str::<MessageDto>(&ack).unwrap().sequence,
        1_000_001
    );
    drop(db);
    let db = Database::open(&name, false).await.unwrap();
    assert_eq!(
        db.read(SCOPE, 10, 11).await.unwrap()[0].payload,
        "v1 history"
    );
    assert_eq!(db.pending("alice", "").await.unwrap().0.len(), 1);
    assert_eq!(
        db.send(
            SCOPE,
            NONCE,
            "body".into(),
            message("ignored retry canonical")
        )
        .await
        .unwrap(),
        ack
    );
    cleanup(&name, db).await;
}

#[tokio_target_test]
async fn pending_reopen_pagination_account_scope_and_conflict() {
    let name = name("pending");
    let db = Database::open(&name, false).await.unwrap();
    for i in 0..18 {
        db.put_pending(pending("alice", SCOPE, &format!("{i:02}"), "same body"))
            .await
            .unwrap();
    }
    db.put_pending(pending("bob", SCOPE, "00", "other account"))
        .await
        .unwrap();
    db.put_pending(pending("alice", "channel:1:1", "00", "other conversation"))
        .await
        .unwrap();
    let mut retry = pending("alice", SCOPE, "00", "same body");
    retry.error = Some("lost acknowledgement".into());
    db.put_pending(retry).await.unwrap();
    assert!(
        db.put_pending(pending("alice", SCOPE, "00", "conflict"))
            .await
            .unwrap_err()
            .contains("different payload")
    );
    drop(db);
    let db = Database::open(&name, false).await.unwrap();
    let (first, cursor) = db.pending("alice", "").await.unwrap();
    assert_eq!(first.len(), 16);
    let (second, end) = db.pending("alice", &cursor).await.unwrap();
    assert_eq!(second.len(), 3);
    assert!(db.pending("alice", &end).await.unwrap().0.is_empty());
    let all: Vec<_> = first.into_iter().chain(second).collect();
    assert!(all.iter().all(|r| r.account == "alice"));
    assert_eq!(all.iter().filter(|r| r.scope == SCOPE).count(), 18);
    assert_eq!(
        all.iter()
            .find(|r| r.scope == SCOPE && r.nonce == "00")
            .unwrap()
            .error
            .as_deref(),
        Some("lost acknowledgement")
    );
    assert_eq!(
        db.pending("bob", "").await.unwrap().0[0].payload,
        "other account"
    );
    assert!(db.pending("bob", &cursor).await.is_err());
    assert!(db.pending("alice", "not json").await.is_err());
    cleanup(&name, db).await;
}

#[tokio_target_test]
async fn send_lost_ack_reopen_dedup_conflict_and_scope_isolation() {
    let name = name("send");
    let db = Database::open(&name, false).await.unwrap();
    let original = db
        .send(SCOPE, NONCE, "original body".into(), message("canonical"))
        .await
        .unwrap();
    // The caller loses the acknowledgement, closes its connection, and retries.
    drop(db);
    let db = Database::open(&name, false).await.unwrap();
    assert_eq!(
        db.send(
            SCOPE,
            NONCE,
            "original body".into(),
            message("must not replace canonical")
        )
        .await
        .unwrap(),
        original
    );
    assert!(
        db.send(SCOPE, NONCE, "changed body".into(), message("conflict"))
            .await
            .unwrap_err()
            .contains("different payload")
    );
    assert_eq!(db.read(SCOPE, 1_000_001, 1_000_010).await.unwrap().len(), 1);
    assert_eq!(db.latest(SCOPE).await.unwrap(), 1_000_001);
    db.send(
        "chat:18446744073709551614",
        NONCE,
        "other scope".into(),
        message("other"),
    )
    .await
    .unwrap();
    assert_eq!(
        db.latest("chat:18446744073709551614").await.unwrap(),
        1_000_001
    );
    cleanup(&name, db).await;
}

#[tokio_target_test]
async fn concurrent_connections_dedup_and_allocate_distinct_sequences() {
    let name = name("concurrent");
    let a = Database::open(&name, false).await.unwrap();
    let b = Database::open(&name, false).await.unwrap();
    let (one, two) = together(
        a.send(SCOPE, NONCE, "same".into(), message("first")),
        b.send(SCOPE, NONCE, "same".into(), message("second")),
    )
    .await;
    assert_eq!(one.unwrap(), two.unwrap());
    let (one, two) = together(
        a.send(
            SCOPE,
            "00000000-0000-4000-8000-000000000002",
            "a".into(),
            message("a"),
        ),
        b.send(
            SCOPE,
            "00000000-0000-4000-8000-000000000003",
            "b".into(),
            message("b"),
        ),
    )
    .await;
    let one: MessageDto = serde_json::from_str(&one.unwrap()).unwrap();
    let two: MessageDto = serde_json::from_str(&two.unwrap()).unwrap();
    assert_ne!(one.sequence, two.sequence);
    let rows = a.read(SCOPE, 1_000_001, 1_000_010).await.unwrap();
    assert_eq!(
        rows.iter().map(|r| r.sequence).collect::<Vec<_>>(),
        vec![1_000_001, 1_000_002, 1_000_003]
    );
    let nonce = "00000000-0000-4000-8000-000000000004";
    let (one, two) = together(
        a.send(SCOPE, nonce, "left".into(), message("left")),
        b.send(SCOPE, nonce, "right".into(), message("right")),
    )
    .await;
    assert_ne!(
        one.is_ok(),
        two.is_ok(),
        "only one conflicting nonce may commit"
    );
    assert_eq!(a.read(SCOPE, 1_000_001, 1_000_010).await.unwrap().len(), 4);
    drop(b);
    cleanup(&name, a).await;
}

#[tokio_target_test]
async fn promotion_abort_after_request_success_preserves_pending_and_history() {
    let name = name("promotion");
    let db = Database::open(&name, false).await.unwrap();
    db.put_pending(pending("alice", SCOPE, NONCE, "retry me"))
        .await
        .unwrap();
    db.write(SCOPE, vec![row(10, "existing")], false)
        .await
        .unwrap();
    abort_next_message_put();
    assert!(
        db.promote("alice", SCOPE, NONCE, row(10, "uncommitted"))
            .await
            .is_err()
    );
    drop(db);
    let db = Database::open(&name, false).await.unwrap();
    assert_eq!(
        db.pending("alice", "").await.unwrap().0[0].payload,
        "retry me"
    );
    assert_eq!(db.read(SCOPE, 10, 11).await.unwrap()[0].payload, "existing");
    db.promote("alice", SCOPE, NONCE, row(10, "committed"))
        .await
        .unwrap();
    assert!(db.pending("alice", "").await.unwrap().0.is_empty());
    assert_eq!(
        db.read(SCOPE, 10, 11).await.unwrap()[0].payload,
        "committed"
    );
    cleanup(&name, db).await;
}

#[tokio_target_test]
async fn write_and_read_bounds_reject_without_partial_commit() {
    let name = name("bounds");
    let db = Database::open(&name, false).await.unwrap();
    for (start, end) in [(0, 1), (2, 1), (1, 62), (MAX_SAFE, MAX_SAFE + 1)] {
        assert!(db.read(SCOPE, start, end).await.is_err());
    }
    assert!(db.read(SCOPE, 1, 1).await.unwrap().is_empty());
    for bad in [
        row(0, "bad"),
        row(MAX_SAFE, "bad"),
        Row {
            revision: 0,
            ..row(2, "bad")
        },
        Row {
            version: 2,
            ..row(2, "bad")
        },
        Row {
            tombstone: 1,
            ..row(2, "bad")
        },
        row(2, &"я".repeat(MAX_PAYLOAD_BYTES / 2 + 1)),
    ] {
        assert!(
            db.write(SCOPE, vec![row(1, "must not commit"), bad], false)
                .await
                .is_err()
        );
        assert!(db.read(SCOPE, 1, 3).await.unwrap().is_empty());
    }
    assert!(
        db.write(SCOPE, (1..=61).map(|i| row(i, "x")).collect(), false)
            .await
            .is_err()
    );
    assert!(
        db.write(
            SCOPE,
            (1..=17)
                .map(|i| row(i, &"x".repeat(MAX_PAGE_BYTES / 16)))
                .collect(),
            false
        )
        .await
        .is_err()
    );
    assert!(
        db.put_pending(pending(
            "alice",
            SCOPE,
            NONCE,
            &"x".repeat(MAX_PAYLOAD_BYTES + 1)
        ))
        .await
        .is_err()
    );
    assert!(
        db.send(
            SCOPE,
            NONCE,
            "x".repeat(MAX_PAYLOAD_BYTES + 1),
            message("x")
        )
        .await
        .is_err()
    );
    assert!(
        db.send(
            SCOPE,
            NONCE,
            "body".into(),
            message(&"x".repeat(MAX_PAYLOAD_BYTES))
        )
        .await
        .is_err()
    );
    assert_eq!(db.latest(SCOPE).await.unwrap(), 1_000_000);
    db.write(SCOPE, vec![row(1, &"x".repeat(MAX_PAYLOAD_BYTES))], false)
        .await
        .unwrap();
    db.write(SCOPE, vec![row(1, "must not overwrite")], true)
        .await
        .unwrap();
    assert_eq!(
        db.read(SCOPE, 1, 2).await.unwrap()[0].payload.len(),
        MAX_PAYLOAD_BYTES
    );
    cleanup(&name, db).await;
}

#[tokio_target_test]
async fn corrupt_records_reject_reads_latest_pending_and_send() {
    let name = name("corruption");
    let db = Database::open(&name, false).await.unwrap();
    raw_put(
        &db.db,
        "messages",
        encode(&StoredRow {
            scope: SCOPE.into(),
            row: Row {
                version: 2,
                ..row(1_000_001, "corrupt")
            },
        })
        .unwrap(),
    )
    .await
    .unwrap();
    assert!(db.read(SCOPE, 1_000_001, 1_000_002).await.is_err());
    assert!(db.latest(SCOPE).await.is_err());
    assert!(
        db.send(SCOPE, NONCE, "body".into(), message("x"))
            .await
            .is_err()
    );
    raw_put(
        &db.db,
        "pending_messages",
        encode(&pending(
            "alice",
            SCOPE,
            NONCE,
            &"x".repeat(MAX_PAYLOAD_BYTES + 1),
        ))
        .unwrap(),
    )
    .await
    .unwrap();
    assert!(db.pending("alice", "").await.is_err());
    // Bypass write bounds to exercise the read-side aggregate byte guard.
    for i in 1..=17 {
        raw_put(
            &db.db,
            "messages",
            encode(&StoredRow {
                scope: "oversized-page".into(),
                row: row(i, &"x".repeat(MAX_PAYLOAD_BYTES)),
            })
            .unwrap(),
        )
        .await
        .unwrap();
    }
    assert!(
        db.read("oversized-page", 1, 18)
            .await
            .is_err_and(|error| error.contains("page limit"))
    );
    cleanup(&name, db).await;
}

#[tokio_target_test]
async fn rust_payload_boundary_rejects_invalid_json_and_metadata_mismatch() {
    let name = name("payload-corruption");
    let db = Database::open(&name, false).await.unwrap();
    let conversation = ConversationId::Chat(u64::MAX);
    let scope = super::super::scope(conversation);
    let wrapper = super::super::Database(db);
    let request = Before {
        conversation,
        cursor: Some(Cursor {
            sequence: 11,
            id: id(),
        }),
    };
    wrapper
        .0
        .write(&scope, vec![row(10, "not JSON")], false)
        .await
        .unwrap();
    assert!(wrapper.read(request).await.is_err());
    let dto = MessageDto {
        nonce: None,
        version: 1,
        sequence: 9,
        revision: 1,
        message: message("wrong sequence"),
    };
    wrapper
        .0
        .write(
            &scope,
            vec![row(10, &serde_json::to_string(&dto).unwrap())],
            false,
        )
        .await
        .unwrap();
    assert!(
        wrapper
            .read(request)
            .await
            .unwrap_err()
            .contains("metadata mismatch")
    );
    cleanup(&name, wrapper.0).await;
}
