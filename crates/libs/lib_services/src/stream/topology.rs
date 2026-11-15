use lib_protocol::identifiers::StreamId;

use crate::stream::StreamType;

/// Role of a stream within its connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamRole {
    /// Master: closing it closes all children. Only one per connection.
    Master,
    /// Child: lives under master. Its close notifies the master.
    Child,
}

/// What happened when a stream was removed.
#[derive(Debug)]
pub enum TopologyEffect {
    /// A regular child closed; master should be notified.
    ChildClosed { stream_id: StreamId, ty: StreamType },
    /// The master closed; caller should close all `children` and stop the connection.
    MasterClosed { children: Vec<StreamId> },
    /// Unknown id — was never tracked.
    Unknown,
}

/// Tracks master/children for one connection.
///
/// Pure data + `tracing` — no channels, no futures, no shutdown logic.
pub struct StreamGroup {
    master: Option<(StreamId, StreamType)>,
    children: Vec<(StreamId, StreamType)>,
}

impl StreamGroup {
    pub const fn new() -> Self {
        Self {
            master: None,
            children: Vec::new(),
        }
    }

    /// Register the master. Fails if already set.
    pub fn set_master(&mut self, id: StreamId, ty: StreamType) -> Result<(), MasterAlreadySet> {
        if let Some((existing, _)) = self.master {
            tracing::warn!(
                stream_id = %id,
                ?ty,
                existing = %existing,
                "master already registered",
            );
            return Err(MasterAlreadySet);
        }
        self.master = Some((id, ty));
        tracing::debug!(stream_id = %id, ?ty, "master registered");
        Ok(())
    }

    pub fn add_child(&mut self, id: StreamId, ty: StreamType) {
        self.children.push((id, ty));
        tracing::debug!(
            stream_id = %id,
            ?ty,
            n_children = self.children.len(),
            "child registered",
        );
    }

    pub fn master(&self) -> Option<StreamId> {
        self.master.map(|(id, _)| id)
    }

    /// Remove `id` and tell the caller what to do.
    pub fn remove(&mut self, id: StreamId, ty: StreamType) -> TopologyEffect {
        if self.master.is_some_and(|(m, _)| m == id) {
            self.master = None;
            let children: Vec<StreamId> = self.children.drain(..).map(|(c, _)| c).collect();
            tracing::debug!(
                stream_id = %id,
                ?ty,
                n_children = children.len(),
                "master removed → MasterClosed",
            );
            return TopologyEffect::MasterClosed { children };
        }

        if let Some(pos) = self.children.iter().position(|(c, _)| *c == id) {
            self.children.remove(pos);
            tracing::debug!(
                stream_id = %id,
                ?ty,
                n_remaining = self.children.len(),
                "child removed → ChildClosed",
            );
            return TopologyEffect::ChildClosed { stream_id: id, ty };
        }

        tracing::debug!(
            stream_id = %id,
            ?ty,
            "remove: unknown stream id (never tracked)",
        );
        TopologyEffect::Unknown
    }

    pub fn is_master(&self, id: StreamId) -> bool {
        self.master.is_some_and(|(m, _)| m == id)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("master stream already registered")]
pub struct MasterAlreadySet;

#[cfg(test)]
mod tests {
    use super::*;

    fn sid(n: u64) -> StreamId {
        StreamId::new(n)
    }

    fn new_with_master() -> StreamGroup {
        let mut g = StreamGroup::new();
        g.set_master(sid(1), StreamType::Control).unwrap();
        g
    }

    #[test]
    fn new_has_no_master_and_no_children() {
        let g = StreamGroup::new();
        assert_eq!(g.master(), None);
        assert!(!g.is_master(sid(1)));
    }

    #[test]
    fn set_master_once() {
        let g = new_with_master();
        assert_eq!(g.master(), Some(sid(1)));
        assert!(g.is_master(sid(1)));
        assert!(!g.is_master(sid(2)));
    }

    #[test]
    fn set_master_twice_fails_and_keeps_first() {
        let mut g = new_with_master();
        let err = g.set_master(sid(2), StreamType::Control);
        assert!(matches!(err, Err(MasterAlreadySet)));
        // original master is not overwritten
        assert_eq!(g.master(), Some(sid(1)));
    }

    #[test]
    fn add_child_does_not_touch_master() {
        let mut g = new_with_master();
        g.add_child(sid(10), StreamType::VoiceControl);
        g.add_child(sid(11), StreamType::VoiceControl);
        assert_eq!(g.master(), Some(sid(1)));
    }

    #[test]
    fn remove_child_returns_child_closed() {
        let mut g = new_with_master();
        g.add_child(sid(10), StreamType::VoiceControl);

        match g.remove(sid(10), StreamType::VoiceControl) {
            TopologyEffect::ChildClosed { stream_id, ty } => {
                assert_eq!(stream_id, sid(10));
                assert_eq!(ty, StreamType::VoiceControl);
            }
            other => panic!("expected ChildClosed, got {other:?}"),
        }
        assert_eq!(g.master(), Some(sid(1))); // master intact
    }

    #[test]
    fn remove_master_returns_master_closed_with_children() {
        let mut g = new_with_master();
        g.add_child(sid(10), StreamType::VoiceControl);
        g.add_child(sid(11), StreamType::VoiceControl);

        match g.remove(sid(1), StreamType::Control) {
            TopologyEffect::MasterClosed { children } => {
                assert_eq!(children.len(), 2);
                assert!(children.contains(&sid(10)));
                assert!(children.contains(&sid(11)));
            }
            other => panic!("expected MasterClosed, got {other:?}"),
        }
        assert_eq!(g.master(), None);
    }

    #[test]
    fn remove_master_with_no_children() {
        let mut g = new_with_master();
        match g.remove(sid(1), StreamType::Control) {
            TopologyEffect::MasterClosed { children } => assert!(children.is_empty()),
            other => panic!("expected MasterClosed, got {other:?}"),
        }
    }

    #[test]
    fn remove_master_drains_children() {
        let mut g = new_with_master();
        g.add_child(sid(10), StreamType::VoiceControl);
        let _ = g.remove(sid(1), StreamType::Control);

        // removing the child after master was drained → Unknown
        assert!(matches!(
            g.remove(sid(10), StreamType::VoiceControl),
            TopologyEffect::Unknown,
        ));
    }

    #[test]
    fn remove_unknown() {
        let mut g = new_with_master();
        assert!(matches!(
            g.remove(sid(99), StreamType::VoiceControl),
            TopologyEffect::Unknown,
        ));
        // master untouched
        assert_eq!(g.master(), Some(sid(1)));
    }

    #[test]
    fn remove_child_twice_is_unknown_the_second_time() {
        let mut g = new_with_master();
        g.add_child(sid(10), StreamType::VoiceControl);

        let _ = g.remove(sid(10), StreamType::VoiceControl);
        assert!(matches!(
            g.remove(sid(10), StreamType::VoiceControl),
            TopologyEffect::Unknown,
        ));
    }

    #[test]
    fn children_keep_insertion_order() {
        let mut g = new_with_master();
        g.add_child(sid(10), StreamType::VoiceControl);
        g.add_child(sid(20), StreamType::VoiceControl);
        g.add_child(sid(30), StreamType::VoiceControl);

        if let TopologyEffect::MasterClosed { children } = g.remove(sid(1), StreamType::Control) {
            assert_eq!(children, vec![sid(10), sid(20), sid(30)]);
        } else {
            panic!("expected MasterClosed");
        }
    }

    #[test]
    fn remove_middle_child_keeps_others() {
        let mut g = new_with_master();
        g.add_child(sid(10), StreamType::VoiceControl);
        g.add_child(sid(20), StreamType::VoiceControl);
        g.add_child(sid(30), StreamType::VoiceControl);

        let _ = g.remove(sid(20), StreamType::VoiceControl);

        if let TopologyEffect::MasterClosed { children } = g.remove(sid(1), StreamType::Control) {
            assert_eq!(children, vec![sid(10), sid(30)]);
        } else {
            panic!("expected MasterClosed");
        }
    }
}
