//! События Gateway

use crate::gateway::GatewayService;
use crate::StreamType;
use bytes::Bytes;
use lib_protocol::{
    identifiers::{ConnectionId, RequestId, SessionId, StreamId, UserId},
    HeartbeatKind, PermMask, ResumeSecret,
};
use lib_protocol::types::OpenedStream;
use serde::{Deserialize, Serialize};

#[derive(lib_codec::MessagePack)]
#[messagepack(enum_repr = EnumRepr::NameMap)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AuthUpdateReason {
    TokenRefresh,
    PermissionsChanged,
    SessionExtended,
}

#[derive(lib_codec::MessagePack)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ProtocolVersions {
    pub min: u16,
    pub max: u16,
    pub current: u16,
}

impl ProtocolVersions {
    pub const V1: Self = Self {
        min: 1,
        max: 1,
        current: 1,
    };

    pub fn current() -> Self {
        Self::V1
    }

    pub fn supports(&self, version: u16) -> bool {
        version >= self.min && version <= self.max
    }
}

crate::define_service_event! {
    service: GatewayService,

    #[derive(Debug, Clone)]
    pub enum GatewayEvent => pub enum GatewayEventType {
        unknown_error: UnknownGatewayEventType
        repr: u8;

        ServerHello  = 0 => "server_hello" : {
            connection_id: ConnectionId,
            resume_secret: ResumeSecret,
            server_time: i64,
            next_auth_update: i64,
            heartbeat_interval: u16,
            opened_streams: Vec<OpenedStream>,
            protocol_versions: ProtocolVersions,
            perm_mask: PermMask
        },
        AuthUpdated  = 1 => "auth_updated" : {
            perm_mask: PermMask,
            next_update: i64,
            reason: AuthUpdateReason
        },
        Heartbeat    = 2 => "heartbeat" : {
            kind: HeartbeatKind
        },
        StreamOpened = 3 => "stream_opened" : {
            stream_type: StreamType,
            stream_id: StreamId
        },
        StreamClosed = 4 => "stream_closed" : {
            stream_type: StreamType,
            stream_id: StreamId
        },
        Error        = 5 => "error" : {
            code: u16,
            message: Bytes,
            retry_after: Option<u32>,
            request_id: Option<RequestId>
        },
    }
}
