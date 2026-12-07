//! Миграционный оракул §10a для всех команд и событий: новый кодек (`lib_codec`, derive
//! внутри `define_service_*`) обязан давать те же байты, что текущий serde-путь через
//! реальный `Envelope<T>`, и читать его вывод. Покрыт каждый вариант каждого enum.

use std::collections::HashSet;
use std::fmt::Debug;

use bytes::Bytes;
use lib_codec::{Dispatch, WireError, WireErrorKind};
use lib_crypto::secret::Secret32;
use lib_models::chat::{ChatCommand, ChatEvent, ChatMessage, ChatTarget, ChatType};
use lib_models::gateway::{AuthUpdateReason, GatewayCommand, GatewayEvent, ProtocolVersions};
use lib_models::voice_control::{
    ClientId, ErrorCode, PeerInfo, RoomSnapshot, SourceInfo, VoiceControlCommand, VoiceControlEvent,
};
use lib_models::StreamType;
use lib_protocol::envelope::wire::WireEnvelope;
use lib_protocol::envelope::{Envelope, EnvelopeHeader, EnvelopeKind, EnvelopePayload, ServiceKind, ServiceTypeTrait};
use lib_protocol::identifiers::*;
use lib_protocol::types::{
    ConnectionStats, HeartbeatKind, HeartbeatStats, Kind, OpenedStream, ResumeSecret, SourceKind, Utf8Bytes,
    WantedStream,
};
use lib_protocol::types::{Identity, Slot, Ssrc};
use lib_protocol::PermMask;
use lib_utils::time::Timestamp;

type Key = (ServiceKind, EnvelopeKind);

fn header<T: EnvelopePayload>(p: &T) -> EnvelopeHeader {
    EnvelopeHeader {
        request_id: RequestId::now_v7(),
        timestamp: Timestamp::from_micros(1_764_000_000_123_456),
        version: 1,
        service: <T::Service as ServiceTypeTrait>::SERVICE,
        kind: p.envelope_kind(),
    }
}

/// Побайтовое равенство + перекрёстное декодирование для каждого значения.
fn check<T>(name: &str, payloads: Vec<T>)
where
    T: EnvelopePayload + serde::Serialize + Clone + Debug + Dispatch<Key>,
    Envelope<T>: serde::de::DeserializeOwned,
{
    assert!(!payloads.is_empty(), "{name}: no fixtures");
    for p in payloads {
        let h = header(&p);
        let old = rmp_serde::to_vec(&Envelope::from_header(h, p.clone())).expect("old encode");
        let new = WireEnvelope {
            request_id: h.request_id,
            timestamp: h.timestamp,
            version: h.version,
            service: h.service,
            kind: h.kind,
            payload: p.clone(),
        }
        .encode_to_bytes()
        .expect("new encode");
        assert_eq!(&old[..], &new[..], "{name}: wire bytes differ for {p:?}");

        // новый декодер читает старые байты, старый — новые
        let from_old = WireEnvelope::<T>::decode(Bytes::from(old.clone())).expect("new decodes old");
        let from_new: Envelope<T> = rmp_serde::from_slice(&new).expect("old decodes new");
        assert_eq!(format!("{:?}", from_old.payload), format!("{p:?}"), "{name}: new decode");
        assert_eq!(format!("{:?}", from_new.payload), format!("{p:?}"), "{name}: old decode");

        // противоречивый заголовок отвергается ещё до записи
        let other = if h.kind.raw() == 0 { EnvelopeKind::from_command(1) } else { EnvelopeKind::from_command(0) };
        let bad = WireEnvelope {
            request_id: h.request_id,
            timestamp: h.timestamp,
            version: h.version,
            service: h.service,
            kind: other,
            payload: p,
        }
        .encode_to_bytes();
        let err: WireError = bad.expect_err("header/payload mismatch must be rejected");
        assert!(matches!(err.kind, WireErrorKind::Custom(_)), "{name}: {err}");
    }
}

fn target(i: u8) -> ChatTarget {
    match i % 3 {
        0 => ChatTarget::Channel(ChannelId::now_v7()),
        1 => ChatTarget::Chat(ChatId::now_v7()),
        _ => ChatTarget::Guild(GuildId::now_v7()),
    }
}

fn msg() -> ChatMessage {
    ChatMessage {
        id: MessageId::now_v7(),
        target: target(0),
        user_id: UserId::now_v7(),
        content: Utf8Bytes::from("привет, мир 🦀".to_string()),
        created_at: 1_764_000_000_123_456,
        edited_at: Some(-5),
        reply_to: Some(MessageId::now_v7()),
    }
}

#[test]
fn chat_commands_match_serde_for_every_variant() {
    let one: HashSet<ChatId> = std::iter::once(ChatId::now_v7()).collect();
    check(
        "ChatCommand",
        vec![
            ChatCommand::Echo { content: Bytes::from_static(b"hi") },
            ChatCommand::Create { name: "room".into(), chat_type: ChatType::Direct, members: vec![UserId::now_v7()] },
            ChatCommand::Create { name: String::new(), chat_type: ChatType::Group, members: vec![] },
            ChatCommand::Create { name: "g".into(), chat_type: ChatType::Guild(GuildId::now_v7()), members: vec![UserId::now_v7(); 3] },
            ChatCommand::Join { target: target(1), invite_code: None },
            ChatCommand::Join { target: target(2), invite_code: Some("code".into()) },
            ChatCommand::Leave { target: target(0) },
            ChatCommand::Send { target: target(1), content: Bytes::from(vec![7u8; 300]), reply_to: Some(MessageId::now_v7()), nonce: u64::MAX },
            ChatCommand::Send { target: target(0), content: Bytes::new(), reply_to: None, nonce: 0 },
            ChatCommand::Edit { target: target(2), message_id: MessageId::now_v7(), content: Bytes::from_static(b"e") },
            ChatCommand::Delete { target: target(0), message_id: MessageId::now_v7() },
            ChatCommand::Chats { ids: None },
            ChatCommand::Chats { ids: Some(one) },
            ChatCommand::GetHistory { target: target(1), limit: 70_000, before: Some(MessageId::now_v7()) },
            ChatCommand::MarkRead { target: target(2), up_to: MessageId::now_v7() },
        ],
    );
}

#[test]
fn chat_events_match_serde_for_every_variant() {
    let (t, m, u) = (target(0), MessageId::now_v7(), UserId::now_v7());
    check(
        "ChatEvent",
        vec![
            ChatEvent::MessageCreated { message: msg() },
            ChatEvent::Edited { target: t, message_id: m, content: Utf8Bytes::from("ё".to_string()) },
            ChatEvent::Deleted { target: t, message_id: m },
            ChatEvent::Typing { target: t, user_id: u },
            ChatEvent::Pinned { target: t, message_id: m },
            ChatEvent::Unpinned { target: t, message_id: m },
            ChatEvent::Echo { content: Bytes::from_static(b"x") },
            ChatEvent::Read { target: t, user_id: u, up_to: m },
            ChatEvent::Delivered { message_id: m, nonce: 128 },
            ChatEvent::ReactionAdded { target: t, message_id: m, user_id: u, emoji: "👍".into() },
            ChatEvent::ReactionRemoved { target: t, message_id: m, user_id: u, emoji: "👎".into() },
            ChatEvent::Created { target: t, chat_id: ChatId::now_v7(), name: "n".into() },
            ChatEvent::History { target: t, messages: vec![msg(), msg()] },
            ChatEvent::History { target: t, messages: vec![] },
            ChatEvent::Joined { target: t, user_id: u },
            ChatEvent::Left { target: t, user_id: u },
            ChatEvent::Muted { target: t, user_id: u },
            ChatEvent::Unmuted { target: t, user_id: u },
        ],
    );
}

fn hb_all() -> Vec<HeartbeatKind> {
    vec![
        HeartbeatKind::Ping,
        HeartbeatKind::Pong,
        HeartbeatKind::Stats(HeartbeatStats {
            stats: ConnectionStats { rtt: 40, packets_sent: 1, packets_lost: 0, bytes_sent: u64::MAX, bytes_received: 255 },
            sequence: 9,
        }),
    ]
}

#[test]
fn gateway_commands_match_serde_for_every_variant() {
    let secret = ResumeSecret::from_secret(Secret32::from_bytes([7; 32]));
    let versions = ProtocolVersions { min: 1, max: 300, current: 2 };
    let mut v = vec![
        GatewayCommand::Connect { protocol_version: versions, auth_token: Bytes::from_static(b"tok"), wanted_streams: vec![WantedStream { kind: Kind(1) }, WantedStream { kind: Kind(300) }], resume_secret: Some(secret) },
        GatewayCommand::Connect { protocol_version: versions, auth_token: Bytes::new(), wanted_streams: vec![], resume_secret: None },
        GatewayCommand::UpdateAuth { auth_token: Bytes::from(vec![1u8; 70_000]) },
        GatewayCommand::OpenStream { stream_type: StreamType::VoiceControl },
        GatewayCommand::CloseStream { stream_id: StreamId::try_new(5).expect("valid id") },
    ];
    v.extend(hb_all().into_iter().map(|kind| GatewayCommand::Heartbeat { kind }));
    check("GatewayCommand", v);
}

#[test]
fn gateway_events_match_serde_for_every_variant() {
    let user = UserId::now_v7();
    let sid = StreamId::try_new(77).expect("valid id");
    let mut v = vec![
        GatewayEvent::ServerHello {
            connection_id: ConnectionId::new(user),
            resume_secret: ResumeSecret::from_secret(Secret32::from_bytes([9; 32])),
            server_time: 1_764_000_000_000_000,
            next_auth_update: -1,
            heartbeat_interval: 5_000,
            opened_streams: vec![OpenedStream { kind: Kind(1), id: sid }],
            protocol_versions: ProtocolVersions { min: 1, max: 1, current: 1 },
            perm_mask: PermMask::all(),
        },
        GatewayEvent::AuthUpdated { perm_mask: PermMask::from_bytes([3; 16]), next_update: 99, reason: AuthUpdateReason::PermissionsChanged },
        GatewayEvent::AuthUpdated { perm_mask: PermMask::from_bytes([0; 16]), next_update: 0, reason: AuthUpdateReason::TokenRefresh },
        GatewayEvent::StreamOpened { stream_type: StreamType::Chat, stream_id: sid },
        GatewayEvent::StreamClosed { stream_type: StreamType::Presence, stream_id: sid },
        GatewayEvent::Error { code: 429, message: Bytes::from_static(b"slow down"), retry_after: Some(1000), request_id: Some(RequestId::now_v7()) },
        GatewayEvent::Error { code: 0, message: Bytes::new(), retry_after: None, request_id: None },
    ];
    v.extend(hb_all().into_iter().map(|kind| GatewayEvent::Heartbeat { kind }));
    check("GatewayEvent", v);
}

#[test]
fn voice_control_commands_match_serde_for_every_variant() {
    let id = Identity(Ssrc(70_000), Slot(3));
    check(
        "VoiceControlCommand",
        vec![
            VoiceControlCommand::RegisterSource { local_ref: u64::MAX, kind: SourceKind::ProcessAudio, label: "mic".into() },
            VoiceControlCommand::UnregisterSource { local_ref: 0 },
            VoiceControlCommand::Subscribe { source: id },
            VoiceControlCommand::Unsubscribe { source: id },
        ],
    );
}

#[test]
fn voice_control_events_match_serde_for_every_variant() {
    let id = Identity(Ssrc(1), Slot(65_535));
    let client = ClientId(uuid::Uuid::now_v7());
    let snapshot = RoomSnapshot {
        peers: vec![PeerInfo { client_id: client, display_name: "я".into() }],
        sources: vec![SourceInfo { identity: id, owner: client, kind: SourceKind::Screen, label: "screen".into() }],
    };
    check(
        "VoiceControlEvent",
        vec![
            VoiceControlEvent::Snapshot { snapshot },
            VoiceControlEvent::Snapshot { snapshot: RoomSnapshot { peers: vec![], sources: vec![] } },
            VoiceControlEvent::SourceAdded { owner: client, local_ref: 5, identity: id, kind: SourceKind::Mic, label: "m".into() },
            VoiceControlEvent::SourceRemoved { identity: id },
            VoiceControlEvent::Subscribed { subscriber: client, source: id },
            VoiceControlEvent::Unsubscribed { subscriber: client, source: id },
            VoiceControlEvent::Error { request_id: Some(RequestId::now_v7()), code: ErrorCode::Bus, message: "boom".into() },
            VoiceControlEvent::Error { request_id: None, code: ErrorCode::Internal, message: String::new() },
        ],
    );
}

/// §10a: порядок элементов `HashSet` недетерминирован. Байты совпадают со старым путём, пока
/// порядок итерации один и тот же (здесь — один экземпляр), а декодированное множество
/// сравнивается как множество, а не по порядку в строке.
#[test]
fn hash_set_bytes_match_for_same_iteration_order_and_decode_as_a_set() {
    let ids: HashSet<ChatId> = (0..5).map(|_| ChatId::now_v7()).collect();
    let cmd = ChatCommand::Chats { ids: Some(ids.clone()) };
    let h = header(&cmd);
    let old = rmp_serde::to_vec(&Envelope::from_header(h, cmd.clone())).expect("old encode");
    let new = WireEnvelope {
        request_id: h.request_id,
        timestamp: h.timestamp,
        version: h.version,
        service: h.service,
        kind: h.kind,
        payload: cmd,
    }
    .encode_to_bytes()
    .expect("new encode");
    assert_eq!(&old[..], &new[..]);
    let decoded = WireEnvelope::<ChatCommand>::decode(new).expect("decode");
    match decoded.payload {
        ChatCommand::Chats { ids: Some(got) } => assert_eq!(got, ids),
        other => panic!("unexpected {other:?}"),
    }
}
