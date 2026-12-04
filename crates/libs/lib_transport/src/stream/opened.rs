//! Transport-owned bookkeeping for opened streams.

use lib_protocol::identifiers::StreamId;
use rustc_hash::{FxBuildHasher, FxHashMap};
use crate::stream::Kind;

pub use lib_protocol::types::{OpenedStream, WantedStream};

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
