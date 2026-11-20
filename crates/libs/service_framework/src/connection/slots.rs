//! Per-connection stream registry.
//!
//! Every open stream has two pieces of state that must stay together:
//! - the `StreamEventTx` that feeds its handler (`Dispatch` needs it),
//! - the `Kind` it was opened with (`StreamBudget` enforcement needs it).
//!
//! Keeping them in one map under `StreamId` means dispatch and budget
//! accounting can never disagree about which kind a stream is.
//!
//! A secondary `by_kind` index gives O(1) `count_by_kind` and O(m)
//! `iter_by_kind` (m = streams of that kind). The invariant maintained by
//! every mutating method: `by_kind[k]` contains exactly the `StreamId`s of
//! live streams in `inner` whose `Slot::kind == k`, with no duplicates.

use lib_protocol::identifiers::StreamId;
use lib_quic::stream::Kind;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::channel::StreamEventTx;
use crate::role::ServiceRole;

/// One live stream: its `Kind` and the channel that feeds its handler.
pub struct Slot<S: ServiceRole> {
    pub kind: Kind,
    pub tx: StreamEventTx<S>,
}

/// All live streams of one connection.
pub struct Slots<S: ServiceRole> {
    inner: FxHashMap<StreamId, Slot<S>>,
    by_kind: FxHashMap<Kind, FxHashSet<StreamId>>,
}

impl<S: ServiceRole> Slots<S> {
    pub fn new() -> Self {
        Self {
            inner: FxHashMap::default(),
            by_kind: FxHashMap::default(),
        }
    }

    /// Insert a stream. If `stream_id` was already present (any kind),
    /// the old `Slot` is detached from `by_kind` and returned.
    pub fn insert(
        &mut self,
        stream_id: StreamId,
        kind: Kind,
        tx: StreamEventTx<S>,
    ) -> Option<Slot<S>> {
        let old = self.inner.remove(&stream_id);
        if let Some(old) = &old {
            Self::detach(&mut self.by_kind, old.kind, stream_id);
        }
        self.inner.insert(stream_id, Slot { kind, tx });
        self.by_kind.entry(kind).or_default().insert(stream_id);
        old
    }

    pub fn remove(&mut self, stream_id: StreamId) -> Option<Slot<S>> {
        let slot = self.inner.remove(&stream_id)?;
        Self::detach(&mut self.by_kind, slot.kind, stream_id);
        Some(slot)
    }

    pub fn get(&self, stream_id: StreamId) -> Option<&Slot<S>> {
        self.inner.get(&stream_id)
    }

    /// All live streams of a given `Kind`, in unspecified order.
    pub fn iter_by_kind(&self, kind: Kind) -> impl Iterator<Item = (StreamId, &Slot<S>)> + '_ {
        self.by_kind
            .get(&kind)
            .into_iter()
            .flatten()
            .filter_map(move |id| self.inner.get(id).map(|slot| (*id, slot)))
    }

    /// Raw id slice-equivalent for a given `Kind` — cheaper than
    /// `iter_by_kind` when only the ids are needed (e.g. broadcast).
    pub fn ids_by_kind(&self, kind: Kind) -> impl Iterator<Item = StreamId> + '_ {
        self.by_kind.get(&kind).into_iter().flatten().copied()
    }

    /// How many live streams of `kind` this connection holds.
    /// O(1) — reads `by_kind[kind].len()` directly.
    ///
    /// Saturates at `u8::MAX`; `debug_assert` catches the overflow in
    /// debug builds (`StreamBudget::limit_for` is `u8`).
    pub fn count_by_kind(&self, kind: Kind) -> u8 {
        let n = self.by_kind.get(&kind).map_or(0, |v| v.len());
        debug_assert!(
            n <= u8::MAX as usize,
            "more than {} streams of kind {kind} on one connection",
            u8::MAX,
        );
        n.min(u8::MAX as usize) as u8
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Remove `id` from `by_kind[kind]`, dropping the bucket if it empties.
    /// Every mutating path goes through here so the invariant holds.
    fn detach(by_kind: &mut FxHashMap<Kind, FxHashSet<StreamId>>, kind: Kind, id: StreamId) {
        let Some(bucket) = by_kind.get_mut(&kind) else {
            debug_assert!(false, "detach: missing bucket for kind {kind}");
            return;
        };
        if !bucket.remove(&id) {
            debug_assert!(false, "detach: id {id} not in bucket for kind {kind}");
        }
        if bucket.is_empty() {
            by_kind.remove(&kind);
        }
    }
}

impl<S: ServiceRole> Default for Slots<S> {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::stream_channel;
    use crate::error::Result;
    use crate::role::{HandshakeOutcome, StreamContext};
    use crate::testing::MockRole;
    use lib_auth::token::keystore::KeyStore;
    use lib_protocol::PermMask;
    use lib_protocol::bytes::Bytes;
    use lib_quic::{RecvStream, SendStream, Session};
    use std::future::Future;
    use std::net::SocketAddr;
    use std::sync::Arc;

    type S = MockRole;

    const K0: Kind = Kind::new(0);
    const K5: Kind = Kind::new(5);
    const K7: Kind = Kind::new(7);

    fn sid(n: u64) -> StreamId {
        StreamId::new(n)
    }

    fn make_tx() -> StreamEventTx<S> {
        let (tx, _rx) = stream_channel::<S>();
        tx
    }

    fn assert_invariant(s: &Slots<S>) {
        for (kind, ids) in &s.by_kind {
            assert!(!ids.is_empty(), "empty bucket for kind {kind} leaked");
            for id in ids {
                let slot = s
                    .inner
                    .get(id)
                    .unwrap_or_else(|| panic!("by_kind has stale id {id}"));
                assert_eq!(slot.kind, *kind, "wrong kind in bucket {kind}");
            }
        }
        for (id, slot) in &s.inner {
            let ids = s
                .by_kind
                .get(&slot.kind)
                .unwrap_or_else(|| panic!("missing bucket for kind {}", slot.kind));
            assert!(ids.contains(id), "inner id {id} missing from by_kind");
        }
    }

    #[test]
    fn new_is_empty() {
        let s = Slots::<S>::new();
        assert!(s.is_empty());
        assert_eq!(s.len(), 0);
        assert_eq!(s.count_by_kind(K0), 0);
        assert_invariant(&s);
    }

    #[test]
    fn default_equals_new() {
        let s = Slots::<S>::default();
        assert!(s.is_empty());
        assert_invariant(&s);
    }

    #[test]
    fn insert_one() {
        let mut s = Slots::<S>::new();
        assert!(s.insert(sid(1), K5, make_tx()).is_none());
        assert_eq!(s.len(), 1);
        assert!(!s.is_empty());
        assert_eq!(s.count_by_kind(K5), 1);
        assert_eq!(s.count_by_kind(K0), 0);
        assert!(s.get(sid(1)).is_some());
        assert_invariant(&s);
    }

    #[test]
    fn insert_two_same_kind() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K5, make_tx());
        s.insert(sid(2), K5, make_tx());
        assert_eq!(s.count_by_kind(K5), 2);
        assert_eq!(s.count_by_kind(K0), 0);
        assert_invariant(&s);
    }

    #[test]
    fn insert_two_different_kinds() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K0, make_tx());
        s.insert(sid(2), K5, make_tx());
        assert_eq!(s.count_by_kind(K0), 1);
        assert_eq!(s.count_by_kind(K5), 1);
        assert_eq!(s.count_by_kind(K7), 0);
        assert_invariant(&s);
    }

    #[test]
    fn insert_same_id_same_kind_replaces() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K5, make_tx());
        let old = s.insert(sid(1), K5, make_tx());
        assert!(old.is_some());
        assert_eq!(old.unwrap().kind, K5);
        assert_eq!(s.len(), 1);
        assert_eq!(s.count_by_kind(K5), 1);
        assert_invariant(&s);
    }

    #[test]
    fn insert_same_id_different_kind_moves_bucket() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K5, make_tx());
        let old = s.insert(sid(1), K0, make_tx());
        assert!(old.is_some());
        assert_eq!(old.unwrap().kind, K5);

        assert_eq!(s.count_by_kind(K5), 0);
        assert_eq!(s.count_by_kind(K0), 1);
        assert_eq!(s.len(), 1);
        // Old bucket must be dropped, not left as an empty set.
        assert!(!s.by_kind.contains_key(&K5));
        assert_invariant(&s);
    }

    #[test]
    fn remove_one() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K5, make_tx());
        let slot = s.remove(sid(1));
        assert!(slot.is_some());
        assert_eq!(slot.unwrap().kind, K5);
        assert_eq!(s.len(), 0);
        assert_eq!(s.count_by_kind(K5), 0);
        assert!(!s.by_kind.contains_key(&K5));
        assert_invariant(&s);
    }

    #[test]
    fn remove_unknown_is_noop() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K5, make_tx());
        assert!(s.remove(sid(99)).is_none());
        assert_eq!(s.len(), 1);
        assert_eq!(s.count_by_kind(K5), 1);
        assert_invariant(&s);
    }

    #[test]
    fn remove_last_of_kind_drops_bucket() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K0, make_tx());
        s.insert(sid(2), K5, make_tx());
        s.remove(sid(2));
        assert!(!s.by_kind.contains_key(&K5));
        assert!(s.by_kind.contains_key(&K0));
        assert_invariant(&s);
    }

    #[test]
    fn get_returns_correct_slot() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K0, make_tx());
        s.insert(sid(2), K5, make_tx());
        assert_eq!(s.get(sid(1)).unwrap().kind, K0);
        assert_eq!(s.get(sid(2)).unwrap().kind, K5);
        assert!(s.get(sid(3)).is_none());
    }

    #[test]
    fn iter_by_kind_only_matching() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K0, make_tx());
        s.insert(sid(2), K5, make_tx());
        s.insert(sid(3), K5, make_tx());
        s.insert(sid(4), K7, make_tx());

        let k5: Vec<_> = s.iter_by_kind(K5).map(|(id, _)| id).collect();
        assert_eq!(k5.len(), 2);
        assert!(k5.contains(&sid(2)));
        assert!(k5.contains(&sid(3)));

        let k7: Vec<_> = s.iter_by_kind(K7).map(|(id, _)| id).collect();
        assert_eq!(k7, vec![sid(4)]);

        let k0: Vec<_> = s.iter_by_kind(K0).map(|(id, _)| id).collect();
        assert_eq!(k0, vec![sid(1)]);

        let none: Vec<_> = s.iter_by_kind(Kind::new(99)).map(|(id, _)| id).collect();
        assert!(none.is_empty());
    }

    #[test]
    fn ids_by_kind_only_matching() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K0, make_tx());
        s.insert(sid(2), K5, make_tx());
        s.insert(sid(3), K5, make_tx());

        let mut k5: Vec<_> = s.ids_by_kind(K5).collect();
        k5.sort_by_key(|id| *id);
        assert_eq!(k5, vec![sid(2), sid(3)]);

        assert_eq!(s.ids_by_kind(Kind::new(99)).count(), 0);
    }

    #[test]
    fn iter_by_kind_yields_slot_with_matching_kind() {
        let mut s = Slots::<S>::new();
        s.insert(sid(1), K5, make_tx());
        s.insert(sid(2), K5, make_tx());
        for (_, slot) in s.iter_by_kind(K5) {
            assert_eq!(slot.kind, K5);
        }
    }

    #[test]
    fn invariant_after_mixed_ops() {
        let mut s = Slots::<S>::new();

        // Interleave inserts/removes/replacements across three kinds.
        s.insert(sid(1), K0, make_tx());
        s.insert(sid(2), K5, make_tx());
        s.insert(sid(3), K5, make_tx());
        s.insert(sid(4), K7, make_tx());
        assert_invariant(&s);

        s.remove(sid(2));
        assert_invariant(&s);

        s.insert(sid(3), K0, make_tx()); // move 3 from K5 to K0
        assert_invariant(&s);

        s.insert(sid(5), K7, make_tx());
        s.remove(sid(4));
        s.remove(sid(1));
        assert_invariant(&s);

        assert_eq!(s.count_by_kind(K0), 1); // sid(3)
        assert_eq!(s.count_by_kind(K5), 0);
        assert_eq!(s.count_by_kind(K7), 1); // sid(5)
        assert_eq!(s.len(), 2);

        s.remove(sid(3));
        s.remove(sid(5));
        assert_invariant(&s);
        assert!(s.is_empty());
        assert!(s.by_kind.is_empty());
    }

    #[test]
    fn count_by_kind_u8_domain() {
        // Sanity: count is u8, matching StreamBudget::limit_for.
        let mut s = Slots::<S>::new();
        for n in 0..10 {
            s.insert(sid(n), K5, make_tx());
        }
        assert_eq!(s.count_by_kind(K5), 10u8);
        assert_invariant(&s);
    }
}
