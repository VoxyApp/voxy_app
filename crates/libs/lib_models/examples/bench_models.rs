//! Старый serde-путь против `lib_codec` на реальных командах/событиях в полном конверте.
//!   cargo run --release -p lib_models --example bench_models
use std::hint::black_box;
use std::time::Instant;

use bytes::{Bytes, BytesMut};
use lib_codec::Dispatch;
use lib_crypto::secret::Secret32;
use lib_models::chat::{ChatCommand, ChatEvent, ChatMessage, ChatTarget, ChatType};
use lib_models::gateway::{AuthUpdateReason, GatewayCommand, GatewayEvent, ProtocolVersions};
use lib_models::voice_control::{PeerInfo, RoomSnapshot, SourceInfo, VoiceControlEvent, ClientId};
use lib_models::StreamType;
use lib_protocol::envelope::wire::WireEnvelope;
use lib_protocol::envelope::{Envelope, EnvelopeHeader, EnvelopeKind, EnvelopePayload, ServiceKind, ServiceTypeTrait};
use lib_protocol::identifiers::*;
use lib_protocol::types::{ConnectionStats, HeartbeatKind, HeartbeatStats, Identity, Kind, OpenedStream, ResumeSecret, Slot, SourceKind, Ssrc, Utf8Bytes, WantedStream};
use lib_protocol::PermMask;
use lib_utils::time::Timestamp;

type Key = (ServiceKind, EnvelopeKind);
const RUNS: usize = 11;

fn bench<F: FnMut()>(iters: u64, mut f: F) -> f64 {
    for _ in 0..iters / 5 { f(); }
    let mut v: Vec<f64> = (0..RUNS).map(|_| {
        let t = Instant::now();
        for _ in 0..iters { f(); }
        t.elapsed().as_nanos() as f64 / iters as f64
    }).collect();
    v.sort_by(|a, b| a.total_cmp(b));
    v[0]
}

fn target() -> ChatTarget { ChatTarget::Channel(ChannelId::now_v7()) }
fn msg(n: usize) -> ChatMessage {
    ChatMessage {
        id: MessageId::now_v7(), target: target(), user_id: UserId::now_v7(),
        content: Utf8Bytes::from("x".repeat(n)), created_at: 1_764_000_000_123_456,
        edited_at: None, reply_to: Some(MessageId::now_v7()),
    }
}

fn case<T>(name: &str, p: T)
where
    T: EnvelopePayload + serde::Serialize + Clone + Dispatch<Key>,
    Envelope<T>: serde::de::DeserializeOwned,
{
    let h = EnvelopeHeader {
        request_id: RequestId::now_v7(),
        timestamp: Timestamp::from_micros(1_764_000_000_123_456),
        version: 1,
        service: <T::Service as ServiceTypeTrait>::SERVICE,
        kind: p.envelope_kind(),
    };
    let old_env = Envelope::from_header(h, p.clone());
    let new_env = WireEnvelope { request_id: h.request_id, timestamp: h.timestamp, version: 1, service: h.service, kind: h.kind, payload: p };
    let old_bytes = rmp_serde::to_vec(&old_env).unwrap();
    let new_bytes = new_env.encode_to_bytes().unwrap();
    assert_eq!(&old_bytes[..], &new_bytes[..], "{name}: bytes differ");
    let frame: Bytes = new_bytes.clone();

    let n = 300_000;
    let enc_old = bench(n, || { black_box(rmp_serde::to_vec(black_box(&old_env)).unwrap()); });
    let enc_new = bench(n, || { black_box(black_box(&new_env).encode_to_bytes().unwrap()); });
    let mut buf = BytesMut::with_capacity(4096);
    let enc_into = bench(n, || { buf.clear(); black_box(&new_env).encode_into(&mut buf).unwrap(); black_box(&buf); });
    let dec_old = bench(n, || { black_box(rmp_serde::from_slice::<Envelope<T>>(black_box(&old_bytes)).unwrap()); });
    let dec_ref = bench(n, || { black_box(lib_codec::decode_ref::<WireEnvelope<T>>(black_box(&frame)).unwrap()); });
    let dec_own = bench(n, || { black_box(WireEnvelope::<T>::decode(black_box(frame.clone())).unwrap()); });
    println!(
        "{name:<26} {:>4}B | enc old {enc_old:>6.0} new {enc_new:>6.0} ({:>4.2}x) into {enc_into:>6.0} ({:>4.2}x) | dec old {dec_old:>6.0} ref {dec_ref:>6.0} ({:>4.2}x) own {dec_own:>6.0} ({:>4.2}x)",
        frame.len(), enc_new / enc_old, enc_into / enc_old, dec_ref / dec_old, dec_own / dec_old
    );
}

fn main() {
    let t = target();
    let (m, u) = (MessageId::now_v7(), UserId::now_v7());
    println!("ns/op, min of {RUNS} runs; ratios are new/old (lower is better)\n");
    case("Chat Typing (tiny)", ChatEvent::Typing { target: t, user_id: u });
    case("Chat Send", ChatCommand::Send { target: t, content: Bytes::from(vec![7u8; 100]), reply_to: Some(m), nonce: 123_456 });
    case("Chat Create (3 members)", ChatCommand::Create { name: "room".into(), chat_type: ChatType::Guild(GuildId::now_v7()), members: vec![u; 3] });
    case("Chat MessageCreated", ChatEvent::MessageCreated { message: msg(100) });
    case("Chat History (20 msgs)", ChatEvent::History { target: t, messages: (0..20).map(|_| msg(100)).collect() });
    case("Chat Reaction", ChatEvent::ReactionAdded { target: t, message_id: m, user_id: u, emoji: "👍".into() });
    case("Gateway Connect", GatewayCommand::Connect {
        protocol_version: ProtocolVersions { min: 1, max: 2, current: 2 }, auth_token: Bytes::from(vec![1u8; 200]),
        wanted_streams: vec![WantedStream { kind: Kind(1) }; 4], resume_secret: Some(ResumeSecret::from_secret(Secret32::from_bytes([7; 32]))) });
    case("Gateway ServerHello", GatewayEvent::ServerHello {
        connection_id: ConnectionId::new(u), resume_secret: ResumeSecret::from_secret(Secret32::from_bytes([9; 32])),
        server_time: 1_764_000_000_000_000, next_auth_update: 1_764_000_900_000_000, heartbeat_interval: 5_000,
        opened_streams: vec![OpenedStream { kind: Kind(1), id: StreamId::try_new(5).unwrap() }; 3],
        protocol_versions: ProtocolVersions { min: 1, max: 1, current: 1 }, perm_mask: PermMask::all() });
    case("Gateway Heartbeat Stats", GatewayEvent::Heartbeat { kind: HeartbeatKind::Stats(HeartbeatStats {
        stats: ConnectionStats { rtt: 40, packets_sent: 1000, packets_lost: 2, bytes_sent: 1 << 40, bytes_received: 1 << 41 }, sequence: 9 }) });
    case("Gateway AuthUpdated", GatewayEvent::AuthUpdated { perm_mask: PermMask::all(), next_update: 99, reason: AuthUpdateReason::TokenRefresh });
    case("Voice Snapshot (8+16)", VoiceControlEvent::Snapshot { snapshot: RoomSnapshot {
        peers: (0..8).map(|i| PeerInfo { client_id: ClientId(uuid::Uuid::now_v7()), display_name: format!("user-{i}") }).collect(),
        sources: (0..16).map(|i| SourceInfo { identity: Identity(Ssrc(i), Slot(1)), owner: ClientId(uuid::Uuid::now_v7()), kind: SourceKind::Mic, label: format!("src-{i}") }).collect() } });
    let _ = StreamType::Chat;
}
