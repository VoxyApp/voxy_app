//! Stream descriptors exchanged in the gateway handshake.
//!
//! `WantedStream` travels in `ClientHello::Connect::wanted_streams`: it names
//! the control-plane streams the client wants the server to open.
//!
//! `OpenedStream` travels back in `ServerHello::opened_streams`: it names the
//! streams the server actually opened, with the `stream_id` that will appear
//! in the wire prefix.
//!
//! Both carry only `Kind` — `lib_transport`'s wire discriminant. No service-specific
//! enum here: each service declares its own `Kind` constants locally, callers
//! pass them in as plain `Kind` values.

use lib_protocol::identifiers::StreamId;
use rustc_hash::{FxBuildHasher, FxHashMap};
use serde::{Deserialize, Serialize};

use crate::stream::Kind;

/// One entry in `ClientHello::Connect::wanted_streams`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WantedStream {
    pub kind: Kind,
}

impl WantedStream {
    pub const fn new(kind: Kind) -> Self {
        Self { kind }
    }
}

impl From<Kind> for WantedStream {
    fn from(kind: Kind) -> Self {
        Self { kind }
    }
}

/// One entry in `ServerHello.opened_streams`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenedStream {
    pub kind: Kind,
    pub id: StreamId,
}

impl OpenedStream {
    pub const fn new(kind: Kind, stream_id: StreamId) -> Self {
        Self {
            kind,
            id: stream_id,
        }
    }
}

pub struct OpenedStreams {
    streams: FxHashMap<StreamId, OpenedStream>,
}

impl OpenedStreams {
    pub fn new() -> Self {
        Self {
            streams: FxHashMap::default(),
        }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            streams: FxHashMap::with_capacity_and_hasher(capacity, FxBuildHasher),
        }
    }

    pub fn open(&mut self, stream: OpenedStream) {
        self.streams.insert(stream.id, stream);
    }

    pub fn take(&mut self) -> Vec<(Kind, StreamId)> {
        std::mem::take(&mut self.streams)
            .into_values()
            .map(|stream| (stream.kind, stream.id))
            .collect()
    }

    pub fn opened(&mut self, id: StreamId) -> bool {
        self.streams.contains_key(&id)
    }

    pub fn close(&mut self, id: StreamId) {
        self.streams.remove(&id);
    }

    pub fn to_vec(&self) -> Vec<OpenedStream> {
        self.streams.values().copied().collect()
    }
}
