use serde::{Deserialize, Serialize};

use crate::engine::NodeId;

/// Индекс пина (входа или выхода) конкретного узла графа.
#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PortIndex(pub u8);

impl PortIndex {
    pub const PRIMARY: Self = Self(0);

    pub const fn as_u8(self) -> u8 {
        self.0
    }
}

impl From<u8> for PortIndex {
    fn from(idx: u8) -> Self {
        Self(idx)
    }
}

impl std::fmt::Display for PortIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Port({})", self.0)
    }
}

/// Конечная точка ребра графа: узел и его порт (по умолчанию `PortIndex(0)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodePort {
    pub node: NodeId,
    #[serde(default)]
    pub port: PortIndex,
}

impl NodePort {
    pub const fn new(node: NodeId) -> Self {
        Self {
            node,
            port: PortIndex::PRIMARY,
        }
    }

    pub const fn with_port(mut self, port: PortIndex) -> Self {
        self.port = port;
        self
    }

    pub const fn node(self) -> NodeId {
        self.node
    }

    pub const fn port(self) -> PortIndex {
        self.port
    }
}

impl From<NodeId> for NodePort {
    fn from(node: NodeId) -> Self {
        Self::new(node)
    }
}

impl std::fmt::Display for NodePort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.node, self.port.0)
    }
}
