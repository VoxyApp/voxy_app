//! Команды Gateway

use bytes::Bytes;
use lib_protocol::{identifiers::StreamId, ResumeSecret};
use lib_transport::stream::opened::WantedStream;
use serde::Deserialize;

use crate::{
    gateway::{GatewayService, ProtocolVersions},
    stream_type::StreamType,
};

crate::define_service_command! {
    service: GatewayService,

    #[derive(Debug, Clone)]
    pub enum GatewayCommand => pub enum GatewayCommandType {
        unknown_error: UnknownGatewayCommandType
        repr: u8;

        Connect     = 0 => "connect" : {
            protocol_version: ProtocolVersions,
            auth_token: Bytes,
            wanted_streams: Vec<WantedStream>,
            resume_secret: Option<ResumeSecret>
        },

        UpdateAuth  = 1 => "update_auth" : {
            auth_token: Bytes
        },
        OpenStream  = 2 => "open_stream" : {
            stream_type: StreamType
        },
        CloseStream = 3 => "close_stream" : {
            stream_id: StreamId
        },

        Heartbeat = 4 => "heartbeat" : {
            kind: lib_protocol::HeartbeatKind
        }
    }
}
