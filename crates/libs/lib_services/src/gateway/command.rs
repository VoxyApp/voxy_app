//! Команды Gateway

use bytes::Bytes;
use lib_protocol::{StreamType, StreamTypeMask, identifiers::StreamId};
use serde::Deserialize;

crate::define_service_command! {
    service: Gateway,

    #[derive(Debug, Clone)]
    pub enum GatewayCommand => pub enum GatewayCommandType {
        unknown_error: UnknownGatewayCommandType
        repr: u8;

        Connect     = 0 => "connect" : {
            protocol_version: u16,
            auth_token: Bytes,
            wanted_streams: StreamTypeMask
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
    }
}
