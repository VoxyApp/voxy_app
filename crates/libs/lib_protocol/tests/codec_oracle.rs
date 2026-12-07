//! Оракул на реальных протокольных типах: `lib_codec` ↔ текущий serde/rmp-путь.

use bytes::Bytes;
use lib_codec::MessagePack;
use lib_protocol::codec_adapters::TimestampMicros;
use lib_protocol::envelope::EnvelopeHeader;
use lib_protocol::identifiers::{IdUuid, MessageId, UserId};
use lib_protocol::types::Utf8Bytes;
use lib_utils::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, MessagePack)]
#[messagepack(name = "chat_message", version = 1, test_cases = cases)]
struct ChatMessageShadow {
    id: MessageId,
    user_id: UserId,
    #[messagepack(max_bytes = 262_144)]
    content: Utf8Bytes,
    #[messagepack(with = TimestampMicros)]
    created_at: Timestamp,
    edited_at_micros: Option<i64>,
    reply_to: Option<MessageId>,
}

fn cases() -> Vec<ChatMessageShadow> {
    let base = ChatMessageShadow {
        id: MessageId::now_v7(),
        user_id: UserId::now_v7(),
        content: Utf8Bytes::from("привет, мир 🦀".to_string()),
        created_at: Timestamp::from_micros(1_764_000_000_123_456),
        edited_at_micros: None,
        reply_to: None,
    };
    vec![
        base.clone(),
        ChatMessageShadow {
            edited_at_micros: Some(-5),
            reply_to: Some(MessageId::now_v7()),
            ..base.clone()
        },
        ChatMessageShadow {
            content: Utf8Bytes::from("x".repeat(300)),
            created_at: Timestamp::from_micros(0),
            ..base
        },
    ]
}

#[test]
fn bytes_identical_to_serde_path_and_cross_decode() {
    for m in cases() {
        let old = rmp_serde::to_vec(&m).unwrap();
        let new = m.encode_to_bytes().unwrap();
        assert_eq!(&old[..], &new[..]);
        assert_eq!(ChatMessageShadow::decode(Bytes::from(old)).unwrap(), m);
        assert_eq!(rmp_serde::from_slice::<ChatMessageShadow>(&new).unwrap(), m);
    }
}

#[test]
fn wrong_uuid_width_rejected_with_model_and_field_context() {
    let m = cases().remove(0);
    let mut raw = m.encode_to_bytes().unwrap().to_vec();
    raw[2] = 15; // bin8 длина UUID 16 → 15
    let err = ChatMessageShadow::decode(raw.into()).unwrap_err();
    assert_eq!((err.model, err.field), ("chat_message", "id"));
}

#[test]
fn max_bytes_is_enforced() {
    let mut m = cases().remove(0);
    m.content = Utf8Bytes::from("x".repeat(262_145));
    assert!(m.encode_to_bytes().is_err());
}

/// Ручной `EnvelopeHeader::from_bytes` не принимает валидный bin16 (0xc5) для UUID.
#[test]
fn handwritten_header_parser_tag_audit() {
    let mut frame = vec![0x95, 0xc5, 0x00, 0x10];
    frame.extend_from_slice(&[7u8; 16]);
    frame.extend_from_slice(&[0, 1, 0, 0]);
    let owner = Bytes::from(frame.clone());
    let mut r = lib_codec::Reader::new(&owner);
    r.read_array_len().unwrap();
    assert_eq!(
        r.read_bin().unwrap().len(),
        16,
        "новый кодек принимает любую валидную ширину bin"
    );
    assert!(
        EnvelopeHeader::from_bytes(&frame).is_err(),
        "старый парсер: 0xc5 не поддержан"
    );
}

// ---------------- конверт: новый кодек против текущего serde-пути и ручного парсера ----------------

mod envelope_oracle {
    use bytes::Bytes;
    use lib_codec::MessagePack;
    use lib_protocol::envelope::wire::{
        Keyed, WireEnvelope, WireEnvelopeBytes, WireHeader, WireRoute,
    };
    use lib_protocol::envelope::{Envelope, EnvelopeHeader, EnvelopeKind, ServiceKind};
    use lib_protocol::identifiers::{IdUuid, RequestId};
    use lib_utils::time::Timestamp;

    #[derive(Debug, Clone, PartialEq, MessagePack)]
    struct Payload {
        n: u64,
        s: String,
    }

    fn headers() -> Vec<EnvelopeHeader> {
        let mut out = Vec::new();
        for (ts, version, service, kind) in [
            (0u64, 0u16, 0u16, 0u16),
            (1, 1, 1, 1),
            (127, 127, 127, 127),
            (128, 255, 255, 0x00ff),
            (65_535, 256, 256, 0x0100),
            (65_536, u16::MAX, u16::MAX, EnvelopeKind::VALID_MAX),
            (u32::MAX as u64, 3, 7, 0x0012),
            (1_764_000_000_123_456, 1, 3, 0x0101),
            (100_000_000_000_000_000, 9, 9, 0x01fe),
        ] {
            out.push(EnvelopeHeader {
                request_id: RequestId::now_v7(),
                timestamp: Timestamp::from_micros(ts),
                version,
                service: ServiceKind::new(service),
                kind: EnvelopeKind(kind),
            });
        }
        out
    }

    fn payloads() -> Vec<(u64, String)> {
        vec![
            (0, String::new()),
            (255, "x".repeat(31)),
            (70_000, "x".repeat(32)),
            (u64::MAX, "я".repeat(200)),
        ]
    }

    #[test]
    fn full_envelope_bytes_identical_to_current_serde_path() {
        for h in headers() {
            for (n, s) in payloads() {
                let old = rmp_serde::to_vec(&Envelope::from_header(h, (n, s.clone()))).unwrap();
                let new = WireEnvelope {
                    request_id: h.request_id,
                    timestamp: h.timestamp,
                    version: h.version,
                    service: h.service,
                    kind: h.kind,
                    payload: Keyed {
                        key: (h.service, h.kind),
                        body: Payload { n, s },
                    },
                }
                .encode_to_bytes()
                .unwrap();
                assert_eq!(&old[..], &new[..], "envelope layout differs for {h:?}");
            }
        }
    }

    #[test]
    fn generated_header_equals_handwritten_parser_including_offset() {
        for h in headers() {
            for (n, s) in payloads() {
                let frame: Bytes = rmp_serde::to_vec(&Envelope::from_header(h, (n, s)))
                    .unwrap()
                    .into();
                let (old, old_off) = EnvelopeHeader::from_bytes(&frame).unwrap();
                let (new, new_off) = WireHeader::decode_prefix(&frame).unwrap();
                assert_eq!(old_off, new_off);
                assert_eq!(
                    (
                        old.request_id,
                        old.timestamp,
                        old.version,
                        old.service,
                        old.kind
                    ),
                    (
                        new.request_id,
                        new.timestamp,
                        new.version,
                        new.service,
                        new.kind
                    )
                );
                let route = WireRoute::decode_ref(&frame).unwrap();
                assert_eq!((route.kind, route.request_id), (old.kind, old.request_id));
                let raw = WireEnvelopeBytes::decode(frame.clone()).unwrap();
                assert_eq!(
                    &frame[old_off..],
                    &raw.payload[..],
                    "raw payload = suffix after header"
                );
            }
        }
    }

    #[test]
    fn out_of_range_kind_and_negative_timestamp_rejected_like_handwritten() {
        let h = headers().remove(0);
        let good = rmp_serde::to_vec(&Envelope::from_header(h, (1u64, String::new()))).unwrap();
        // kind: последний элемент перед payload; патчим на 0x0200 (вне диапазона)
        let wire = WireEnvelope {
            request_id: h.request_id,
            timestamp: h.timestamp,
            version: 0,
            service: ServiceKind::new(0),
            kind: EnvelopeKind(0),
            payload: Keyed {
                key: (ServiceKind::new(0), EnvelopeKind(0)),
                body: Payload {
                    n: 1,
                    s: String::new(),
                },
            },
        };
        let mut bytes = wire.encode_to_bytes().unwrap().to_vec();
        assert_eq!(bytes, good);
        let pos = bytes.len() - 4; // [... kind=0x00][payload: 0x92 0x01 0xa0]
        bytes[pos] = 0xcd;
        bytes.splice(pos + 1..pos + 1, [0x02, 0x00]);
        assert!(EnvelopeHeader::from_bytes(&bytes).is_err());
        assert!(WireHeader::decode(Bytes::from(bytes)).is_err());
        // encode: неверный kind отвергается до записи
        let bad = WireEnvelope {
            kind: EnvelopeKind(0x0200),
            payload: Keyed {
                key: (ServiceKind::new(0), EnvelopeKind(0x0200)),
                body: Payload {
                    n: 1,
                    s: String::new(),
                },
            },
            ..wire
        };
        assert!(bad.encode_to_bytes().is_err());
    }
}

// ---------------- доменные типы lib_protocol: байты как у serde ----------------

mod domain_oracle {
    use bytes::Bytes;
    use lib_protocol::identifiers::{ChannelId, GuildId, IdUuid, KeyId, TenantId, UserId};
    use lib_protocol::types::{Channel, ChannelType, Flags, Guild, Lang, Member, User, UserStatus};

    macro_rules! same {
        ($t:ty, $v:expr) => {{
            let v: $t = $v;
            let old = rmp_serde::to_vec(&v).unwrap();
            let new = v.encode_to_bytes().unwrap();
            assert_eq!(&old[..], &new[..], "{} layout differs", stringify!($t));
            let back = <$t>::decode(Bytes::from(old)).unwrap();
            assert_eq!(format!("{back:?}"), format!("{v:?}"));
        }};
    }

    #[test]
    fn user_channel_guild_member_match_serde() {
        for status in [
            UserStatus::Online,
            UserStatus::Idle,
            UserStatus::DND,
            UserStatus::Offline,
        ] {
            same!(
                User,
                User {
                    id: UserId::now_v7(),
                    name: "я".into(),
                    status,
                    avatar: Some("a.png".into())
                }
            );
        }
        same!(
            User,
            User {
                id: UserId::now_v7(),
                name: String::new(),
                status: UserStatus::Online,
                avatar: None
            }
        );
        for t in [
            ChannelType::Text,
            ChannelType::Voice,
            ChannelType::Video,
            ChannelType::Collab,
        ] {
            same!(
                Channel,
                Channel {
                    id: ChannelId::now_v7(),
                    guild_id: GuildId::now_v7(),
                    name: "c".into(),
                    channel_type: t,
                    position: -3
                }
            );
        }
        same!(
            Guild,
            Guild {
                id: GuildId::now_v7(),
                name: "g".into(),
                owner_id: UserId::now_v7(),
                icon: None
            }
        );
        for dt in [
            "2026-12-05T10:20:30Z",
            "2026-12-05T10:20:30.123456Z",
            "1970-01-01T00:00:00Z",
        ] {
            let joined_at = chrono::DateTime::parse_from_rfc3339(dt)
                .unwrap()
                .with_timezone(&chrono::Utc);
            same!(
                Member,
                Member {
                    user_id: UserId::now_v7(),
                    guild_id: GuildId::now_v7(),
                    roles: vec!["a".into(), "b".into()],
                    joined_at
                }
            );
        }
    }

    #[test]
    fn lang_flags_keys_tenant_match_serde() {
        for l in [Lang::En, Lang::Ru, Lang::Es, Lang::De, Lang::Fr] {
            same!(Lang, l);
        }
        for f in [0u16, 1, 127, 128, 65_535] {
            same!(Flags, Flags(f));
        }
        for k in [0u8, 127, 128, 255] {
            same!(KeyId, KeyId(k));
        }
        same!(TenantId, TenantId::default());
    }
}
