use bytes::Bytes;
use serde::{Deserialize, Serialize};

use crate::{
    identifiers::{RequestId, SessionId, StreamId, UserId},
    HeartbeatKind, PermMask, StreamType,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
#[non_exhaustive]
pub enum ControlEvent {
    ServerHello {
        user_id: UserId,
        session_id: SessionId,
        server_time: i64,
        next_auth_update: u32,
        heartbeat_interval: u16,
        opened_streams: Vec<(StreamType, StreamId)>,
        protocol_versions: ProtocolVersions,
        perm_mask: PermMask,
    },

    AuthUpdated {
        perm_mask: PermMask,
        next_update: u32,
        reason: AuthUpdateReason,
    },

    Heartbeat {
        /// Тип heartbeat'а
        #[serde(default)]
        kind: HeartbeatKind,
    },

    StreamOpened {
        stream_type: StreamType,
        stream_id: StreamId,
    },

    StreamClosed {
        stream_type: StreamType,
        stream_id: StreamId,
    },

    Error {
        code: u16,
        message: Bytes,
        retry_after: Option<u32>,
        request_id: Option<RequestId>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AuthUpdateReason {
    TokenRefresh,
    PermissionsChanged,
    SessionExtended,
}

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
        Self {
            min: 1,
            max: 1,
            current: 1,
        }
    }

    pub fn supports(&self, version: u16) -> bool {
        version >= self.min && version <= self.max
    }
}
