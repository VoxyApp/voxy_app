//! События VoiceControl

use crate::voice_control::VoiceControlService;
use lib_protocol::{Identity, SourceKind, identifiers::RequestId};
use serde::{Deserialize, Serialize};

#[derive(lib_codec::MessagePack)]
#[messagepack(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ClientId(#[messagepack(with = lib_protocol::codec_adapters::UuidBin)] pub uuid::Uuid);

impl ClientId {
    pub fn new() -> Self {
        Self(uuid::Uuid::now_v7())
    }
}

impl std::fmt::Display for ClientId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomSnapshot {
    pub peers: Vec<PeerInfo>,
    pub sources: Vec<SourceInfo>,
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerInfo {
    pub client_id: ClientId,
    pub display_name: String,
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceInfo {
    pub identity: Identity,
    pub owner: ClientId,
    pub kind: SourceKind,
    pub label: String,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde_repr::Serialize_repr,
    serde_repr::Deserialize_repr,
)]
#[derive(lib_codec::MessagePack)]
#[messagepack(enum_repr = EnumRepr::Integer, discriminant = Discriminant::U16)]
#[repr(u16)]
pub enum ErrorCode {
    Internal = 0,
    RoomClosed = 1,
    ClientNotFound = 2,
    TooManySources = 3,
    DuplicateLocalRef = 4,
    SourceNotFound = 5,
    CannotSubscribeToSelf = 6,
    SsrcRangeExhausted = 7,
    IncomingClosed = 8,
    Bus = 9,
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Internal => "internal",
            Self::RoomClosed => "room_closed",
            Self::ClientNotFound => "client_not_found",
            Self::TooManySources => "too_many_sources",
            Self::DuplicateLocalRef => "duplicate_local_ref",
            Self::SourceNotFound => "source_not_found",
            Self::CannotSubscribeToSelf => "cannot_subscribe_to_self",
            Self::SsrcRangeExhausted => "ssrc_range_exhausted",
            Self::IncomingClosed => "incoming_closed",
            Self::Bus => "bus",
        })
    }
}

crate::define_service_event! {
    service: VoiceControlService,

    #[derive(Debug, Clone)]
    pub enum VoiceControlEvent => pub enum VoiceControlEventType {
        unknown_error: UnknownVoiceControlEventType
        repr: u8;

        Snapshot      = 0 => "snapshot" : { snapshot: RoomSnapshot },
        SourceAdded   = 1 => "source_added" : {
            owner: ClientId,
            local_ref: u64,
            identity: Identity,
            kind: SourceKind,
            label: String
        },
        SourceRemoved = 2 => "source_removed" : {
            identity: Identity
        },
        Subscribed    = 3 => "subscribed" : {
            subscriber: ClientId,
            source: Identity
        },
        Unsubscribed  = 4 => "unsubscribed" : {
            subscriber: ClientId,
            source: Identity
        },
        Error         = 5 => "error" : {
            request_id: Option<RequestId>,
            code: ErrorCode,
            message: String
        },
    }
}
