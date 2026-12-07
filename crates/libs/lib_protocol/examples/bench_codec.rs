//! Сравнение старого и нового кодека. Запуск:
//!   cargo run --release -p lib_protocol --example bench_codec
use std::hint::black_box;
use std::time::Instant;

use bytes::{Bytes, BytesMut};
use lib_codec::MessagePack;
use lib_protocol::codec_adapters::TimestampMicros;
use lib_protocol::envelope::wire::{Keyed, WireEnvelope, WireEnvelopeBytes, WireHeader, WireRoute};
use lib_protocol::envelope::{Envelope, EnvelopeHeader, EnvelopeKind, ServiceKind};
use lib_protocol::identifiers::{IdUuid, MessageId, RequestId, UserId};
use lib_protocol::types::Utf8Bytes;
use lib_utils::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, MessagePack)]
struct ChatMessage {
    id: MessageId,
    user_id: UserId,
    content: Utf8Bytes,
    #[messagepack(with = TimestampMicros)]
    created_at: Timestamp,
    edited_at: Option<i64>,
    reply_to: Option<MessageId>,
}

#[derive(Debug, Clone, MessagePack)]
struct Payload {
    n: u64,
    s: String,
}

const RUNS: usize = 15;

/// Минимум ns/op по RUNS прогонам (устойчив к шуму на общем ядре).
fn bench<F: FnMut()>(iters: u64, mut f: F) -> f64 {
    for _ in 0..iters / 10 {
        f();
    }
    let mut v: Vec<f64> = (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            for _ in 0..iters {
                f();
            }
            t.elapsed().as_nanos() as f64 / iters as f64
        })
        .collect();
    v.sort_by(|a, b| a.total_cmp(b));
    v[0]
}

fn row(name: &str, old: f64, new: f64) {
    println!("{name:<44} old {old:>8.1} ns   new {new:>8.1} ns   new/old {:>5.2}x", new / old);
}

fn main() {
    // ---- заголовок конверта ----
    let env = WireEnvelope {
        request_id: RequestId::now_v7(),
        timestamp: Timestamp::from_micros(1_764_000_000_123_456),
        version: 1,
        service: ServiceKind::new(3),
        kind: EnvelopeKind(0x0012),
        payload: Keyed { key: (ServiceKind::new(3), EnvelopeKind(0x0012)), body: Payload { n: 70_000, s: "x".repeat(40) } },
    };
    let frame: Bytes = env.encode_to_bytes().unwrap();

    let (old_h, old_off) = EnvelopeHeader::from_bytes(&frame).unwrap();
    let (new_h, new_off) = WireHeader::decode_prefix(&frame).unwrap();
    assert_eq!(old_off, new_off);
    assert_eq!((old_h.request_id, old_h.timestamp, old_h.version, old_h.service, old_h.kind),
               (new_h.request_id, new_h.timestamp, new_h.version, new_h.service, new_h.kind));
    let route = WireRoute::decode_ref(&frame).unwrap();
    assert_eq!((route.kind, route.request_id), (old_h.kind, old_h.request_id));

    println!("== envelope header ({} byte frame, header ends at byte {old_off}) ==", frame.len());
    let n = 5_000_000;
    let old = bench(n, || { black_box(EnvelopeHeader::from_bytes(black_box(&frame)).unwrap()); });
    let prefix = bench(n, || { black_box(WireHeader::decode_prefix(black_box(&frame)).unwrap()); });
    let by_ref = bench(n, || { black_box(WireHeader::decode_ref(black_box(&frame)).unwrap()); });
    let owned = bench(n, || { black_box(WireHeader::decode(black_box(frame.clone())).unwrap()); });
    let sparse = bench(n, || { black_box(WireRoute::decode_ref(black_box(&frame)).unwrap()); });
    let raw = bench(n, || { black_box(WireEnvelopeBytes::decode_ref(black_box(&frame)).unwrap()); });
    let split = bench(n, || { black_box(Envelope::<Bytes>::split(black_box(&frame)).unwrap()); });
    row("header: decode_prefix(&Bytes) vs from_bytes", old, prefix);
    row("header: decode_ref(&Bytes)", old, by_ref);
    row("header: decode(Bytes) (+refcount clone)", old, owned);
    row("route (sparse kind+request_id)", old, sparse);
    row("full view with raw payload (vs header)", old, raw);
    row("full view with raw payload (vs split)", split, raw);

    // ---- модель сообщения ----
    let msg = ChatMessage {
        id: MessageId::now_v7(),
        user_id: UserId::now_v7(),
        content: Utf8Bytes::from("привет, мир — тестовое сообщение чата 🦀".to_string()),
        created_at: Timestamp::from_micros(1_764_000_000_123_456),
        edited_at: None,
        reply_to: Some(MessageId::now_v7()),
    };
    let old_bytes = rmp_serde::to_vec(&msg).unwrap();
    let new_bytes = msg.encode_to_bytes().unwrap();
    assert_eq!(&old_bytes[..], &new_bytes[..], "wire bytes must be identical");

    println!("\n== chat message model ({} bytes) ==", new_bytes.len());
    let n = 2_000_000;
    let old_enc = bench(n, || { black_box(rmp_serde::to_vec(black_box(&msg)).unwrap()); });
    let new_enc = bench(n, || { black_box(black_box(&msg).encode_to_bytes().unwrap()); });
    let mut buf = BytesMut::with_capacity(256);
    let new_enc_reuse = bench(n, || { buf.clear(); black_box(&msg).encode_into(&mut buf).unwrap(); black_box(&buf); });
    let old_dec = bench(n, || { black_box(rmp_serde::from_slice::<ChatMessage>(black_box(&old_bytes)).unwrap()); });
    let new_dec = bench(n, || { black_box(ChatMessage::decode(black_box(new_bytes.clone())).unwrap()); });
    row("encode: to_vec vs encode_to_bytes", old_enc, new_enc);
    row("encode: to_vec vs encode_into(reused buf)", old_enc, new_enc_reuse);
    row("decode: from_slice vs decode(Bytes)", old_dec, new_dec);
}
