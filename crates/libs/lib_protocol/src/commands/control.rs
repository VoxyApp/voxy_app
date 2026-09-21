use crate::{
    envelope::EnvelopeKind, identifiers::StreamId, CommandType, HeartbeatKind, ServiceType,
    StreamType, StreamTypeMask,
};
use bytes::Bytes;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action")]
#[non_exhaustive]
pub enum ControlCommand {
    Connect {
        protocol_version: u16,
        auth_token: Bytes,
        /// BitMask for wanted streams
        wanted_streams: StreamTypeMask,
    },

    UpdateAuth {
        auth_token: Bytes,
    },

    OpenStream {
        stream_type: StreamType,
    },

    CloseStream {
        stream_id: StreamId,
    },
}

impl ControlCommand {
    pub const fn as_type(&self) -> CommandType {
        match self {
            ControlCommand::Connect { .. } => CommandType::Connect,
            ControlCommand::UpdateAuth { .. } => CommandType::UpdateAuth,
            ControlCommand::OpenStream { .. } => CommandType::Create,
            ControlCommand::CloseStream { .. } => CommandType::Delete,
        }
    }

    pub const fn as_kind(&self) -> EnvelopeKind {
        let cmd = match self {
            ControlCommand::Connect { .. } => CommandType::Connect,
            ControlCommand::UpdateAuth { .. } => CommandType::UpdateAuth,
            ControlCommand::OpenStream { .. } => CommandType::Create,
            ControlCommand::CloseStream { .. } => CommandType::Delete,
        };

        EnvelopeKind::Command(cmd)
    }

    pub const fn service(&self) -> ServiceType {
        ServiceType::Gateway
    }
}
