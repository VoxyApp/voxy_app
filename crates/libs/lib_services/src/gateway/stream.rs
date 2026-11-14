//! Stream descriptors exchanged in the gateway handshake.
//!
//! `WantedStream` travels in `ClientHello::Connect::wanted_streams`: it names
//! the control-plane streams the client wants the server to open.
//!
//! `OpenedStream` travels back in `ServerHello::opened_streams`: it names the
//! streams the server actually opened, with the `stream_id` that will appear
//! in the wire prefix.
//!
//! Media does **not** go through streams — it travels over datagrams with
//! `Identity(ssrc, slot)`. Streams are command-plane only.

use lib_protocol::identifiers::StreamId;
use serde::{Deserialize, Serialize};

use crate::stream_type::StreamType;

/// One entry in `ClientHello::Connect::wanted_streams`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WantedStream {
    pub ty: StreamType,
}

impl WantedStream {
    pub const fn new(ty: StreamType) -> Self {
        Self { ty }
    }
}

impl From<StreamType> for WantedStream {
    fn from(ty: StreamType) -> Self {
        Self { ty }
    }
}

/// One entry in `ServerHello::opened_streams`.
///
/// `stream_id` matches the id carried in the wire prefix of the corresponding
/// QUIC stream, so the client can map `accept_bi` back to this descriptor
/// without relying on accept order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OpenedStream {
    pub ty: StreamType,
    pub stream_id: StreamId,
}

impl OpenedStream {
    pub const fn new(ty: StreamType, stream_id: StreamId) -> Self {
        Self { ty, stream_id }
    }
}
