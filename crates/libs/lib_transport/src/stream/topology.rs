//! Master/children topology for one connection.
//!
//! Tracks `StreamId` lifecycle together with each stream's wire `Kind`.
//! `Kind` is `lib_transport`'s own wire discriminant — no dependency on upper
//! layers. Callers that need a higher-level enum convert via
//! `StreamType::from_kind` / `StreamType::kind`.
//!
//! Rules:
//! - At most one master per connection (`set_master` after `set_master` → `Err`).
//! - Children can be many, order preserved on `MasterClosed`.
//! - `MasterClosed` drains `children` — caller is expected to close them all.
//! - `ChildClosed` carries the removed stream's `StreamInfo { id, kind }` back out.

use lib_protocol::identifiers::StreamId;

use crate::stream::Kind;

/// `StreamId` paired with its wire `Kind`. `Copy` + small.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamInfo {
    pub id: StreamId,
    pub kind: Kind,
}

impl StreamInfo {
    pub const fn new(id: StreamId, kind: Kind) -> Self {
        Self { id, kind }
    }
}

/// What happened when a stream was removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopologyEffect {
    /// A regular child was removed. Master should be notified.
    ChildClosed { info: StreamInfo },
    /// The master was removed. Caller should close all `children` and stop
    /// the connection.
    MasterClosed { children: Vec<StreamId> },
    /// Unknown id — was never tracked.
    Unknown,
}

/// Tracks master/children for one connection.
///
/// Pure data + `tracing` — no channels, no futures, no shutdown logic.
pub struct StreamGroup {
    master: Option<StreamInfo>,
    children: Vec<StreamInfo>,
}

impl StreamGroup {
    pub const fn new() -> Self {
        Self {
            master: None,
            children: Vec::new(),
        }
    }

    /// Register the master. Fails if already set.
    pub fn set_master(&mut self, id: StreamId, kind: Kind) -> Result<(), MasterAlreadySet> {
        if let Some(existing) = self.master {
            tracing::warn!(
                stream_id = %id,
                kind = %kind,
                existing = %existing.id,
                "master already registered",
            );
            return Err(MasterAlreadySet);
        }
        let info = StreamInfo::new(id, kind);
        self.master = Some(info);
        tracing::debug!(stream_id = %id, kind = %kind, "master registered");
        Ok(())
    }

    pub fn add_child(&mut self, id: StreamId, kind: Kind) {
        self.children.push(StreamInfo::new(id, kind));
        tracing::debug!(
            stream_id = %id,
            kind = %kind,
            n_children = self.children.len(),
            "child registered",
        );
    }

    pub const fn is_master(&self, id: StreamId) -> bool {
        match self.master {
            Some(info) => info.id.eq_const(&id),
            None => false,
        }
    }

    pub const fn master(&self) -> Option<StreamId> {
        match self.master {
            Some(info) => Some(info.id),
            None => None,
        }
    }

    pub const fn is_kind(&self, target: Kind) -> bool {
        match self.master {
            Some(info) => info.kind.raw() == target.raw(),
            None => false,
        }
    }

    pub const fn master_kind(&self) -> Option<Kind> {
        match self.master {
            Some(info) => Some(info.kind),
            None => None,
        }
    }

    /// Remove `id` and tell the caller what to do.
    pub fn remove(&mut self, id: StreamId) -> TopologyEffect {
        if self.master.is_some_and(|info| info.id == id) {
            let info = self.master.take().expect("checked above");
            let children: Vec<StreamId> = std::mem::take(&mut self.children)
                .into_iter()
                .map(|i| i.id)
                .collect();
            tracing::debug!(
                stream_id = %id,
                kind = %info.kind,
                n_children = children.len(),
                "master removed → MasterClosed",
            );
            return TopologyEffect::MasterClosed { children };
        }

        if let Some(pos) = self.children.iter().position(|info| info.id == id) {
            let info = self.children.remove(pos);
            tracing::debug!(
                stream_id = %id,
                kind = %info.kind,
                n_remaining = self.children.len(),
                "child removed → ChildClosed",
            );
            return TopologyEffect::ChildClosed { info };
        }

        tracing::debug!(stream_id = %id, "remove: unknown stream id (never tracked)");
        TopologyEffect::Unknown
    }
}

impl Default for StreamGroup {
    fn default() -> Self {
        Self::new()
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

    fn k(n: u16) -> Kind {
        Kind::new(n)
    }

    fn new_with_master() -> StreamGroup {
        let mut g = StreamGroup::new();
        g.set_master(sid(1), k(0)).unwrap();
        g
    }

    #[test]
    fn new_has_no_master_and_no_children() {
        let g = StreamGroup::new();
        assert_eq!(g.master(), None);
        assert_eq!(g.master_kind(), None);
        assert!(!g.is_master(sid(1)));
    }

    #[test]
    fn default_is_empty() {
        let g = StreamGroup::default();
        assert_eq!(g.master(), None);
    }

    #[test]
    fn set_master_once() {
        let g = new_with_master();
        assert_eq!(g.master(), Some(sid(1)));
        assert_eq!(g.master_kind(), Some(k(0)));
        assert!(g.is_master(sid(1)));
        assert!(!g.is_master(sid(2)));
    }

    #[test]
    fn set_master_twice_fails_and_keeps_first() {
        let mut g = new_with_master();
        let err = g.set_master(sid(2), k(5));
        assert!(matches!(err, Err(MasterAlreadySet)));
        assert_eq!(g.master(), Some(sid(1)));
        assert_eq!(g.master_kind(), Some(k(0)));
    }

    #[test]
    fn is_kind_matches_master_only() {
        let g = new_with_master();
        assert!(g.is_kind(k(0)));
        assert!(!g.is_kind(k(5)));
    }

    #[test]
    fn is_kind_on_empty_group_is_false() {
        let g = StreamGroup::new();
        assert!(!g.is_kind(k(0)));
    }

    #[test]
    fn add_child_does_not_touch_master() {
        let mut g = new_with_master();
        g.add_child(sid(10), k(5));
        g.add_child(sid(11), k(5));
        assert_eq!(g.master(), Some(sid(1)));
    }

    #[test]
    fn add_child_without_master_is_allowed() {
        let mut g = StreamGroup::new();
        g.add_child(sid(10), k(5));
        assert_eq!(g.master(), None);
        g.set_master(sid(1), k(0)).unwrap();
        assert_eq!(g.master(), Some(sid(1)));
    }

    #[test]
    fn remove_child_returns_child_closed_with_info() {
        let mut g = new_with_master();
        g.add_child(sid(10), k(5));

        match g.remove(sid(10)) {
            TopologyEffect::ChildClosed { info } => {
                assert_eq!(info.id, sid(10));
                assert_eq!(info.kind, k(5));
            }
            other => panic!("expected ChildClosed, got {other:?}"),
        }
        assert_eq!(g.master(), Some(sid(1)));
    }

    #[test]
    fn remove_master_returns_master_closed_with_children() {
        let mut g = new_with_master();
        g.add_child(sid(10), k(5));
        g.add_child(sid(11), k(5));

        match g.remove(sid(1)) {
            TopologyEffect::MasterClosed { children } => {
                assert_eq!(children.len(), 2);
                assert!(children.contains(&sid(10)));
                assert!(children.contains(&sid(11)));
            }
            other => panic!("expected MasterClosed, got {other:?}"),
        }
        assert_eq!(g.master(), None);
        assert_eq!(g.master_kind(), None);
    }

    #[test]
    fn remove_master_with_no_children() {
        let mut g = new_with_master();
        match g.remove(sid(1)) {
            TopologyEffect::MasterClosed { children } => assert!(children.is_empty()),
            other => panic!("expected MasterClosed, got {other:?}"),
        }
    }

    #[test]
    fn remove_master_drains_children() {
        let mut g = new_with_master();
        g.add_child(sid(10), k(5));
        let _ = g.remove(sid(1));

        assert_eq!(g.remove(sid(10)), TopologyEffect::Unknown);
    }

    #[test]
    fn remove_unknown() {
        let mut g = new_with_master();
        assert_eq!(g.remove(sid(99)), TopologyEffect::Unknown);
        assert_eq!(g.master(), Some(sid(1)));
    }

    #[test]
    fn remove_child_twice_is_unknown_the_second_time() {
        let mut g = new_with_master();
        g.add_child(sid(10), k(5));

        assert!(matches!(
            g.remove(sid(10)),
            TopologyEffect::ChildClosed { .. }
        ));
        assert_eq!(g.remove(sid(10)), TopologyEffect::Unknown);
    }

    #[test]
    fn children_keep_insertion_order() {
        let mut g = new_with_master();
        g.add_child(sid(10), k(5));
        g.add_child(sid(20), k(5));
        g.add_child(sid(30), k(5));

        if let TopologyEffect::MasterClosed { children } = g.remove(sid(1)) {
            assert_eq!(children, vec![sid(10), sid(20), sid(30)]);
        } else {
            panic!("expected MasterClosed");
        }
    }

    #[test]
    fn remove_middle_child_keeps_others() {
        let mut g = new_with_master();
        g.add_child(sid(10), k(5));
        g.add_child(sid(20), k(5));
        g.add_child(sid(30), k(5));

        assert!(matches!(
            g.remove(sid(20)),
            TopologyEffect::ChildClosed { .. }
        ));

        if let TopologyEffect::MasterClosed { children } = g.remove(sid(1)) {
            assert_eq!(children, vec![sid(10), sid(30)]);
        } else {
            panic!("expected MasterClosed");
        }
    }

    #[test]
    fn master_and_child_with_same_id_is_master() {
        let mut g = new_with_master();
        g.add_child(sid(1), k(5));

        match g.remove(sid(1)) {
            TopologyEffect::MasterClosed { children } => {
                assert_eq!(children, vec![sid(1)]);
            }
            other => panic!("expected MasterClosed, got {other:?}"),
        }
    }

    #[test]
    fn child_kind_is_preserved_per_child() {
        let mut g = new_with_master();
        g.add_child(sid(10), k(1));
        g.add_child(sid(20), k(5));

        match g.remove(sid(10)) {
            TopologyEffect::ChildClosed { info } => assert_eq!(info.kind, k(1)),
            other => panic!("expected ChildClosed, got {other:?}"),
        }
        match g.remove(sid(20)) {
            TopologyEffect::ChildClosed { info } => assert_eq!(info.kind, k(5)),
            other => panic!("expected ChildClosed, got {other:?}"),
        }
    }
}
