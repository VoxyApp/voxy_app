//! Thread-free 1→N fanout for native and browser event loops.
//!
//! The owner registers subscriptions and publishes inline; receivers can be moved
//! into async tasks. No worker, blocking send, or per-event routing allocation is used.
use std::collections::HashMap;

use lib_protocol::Identity;

use crate::{BusKind, BusReceiverAsync, Error, OverflowPolicy, Result};

/// One publisher's bounded subscriptions, owned by the UI/event-loop task.
/// Share the owner with `Rc<RefCell<_>>` if necessary; no `Send` workaround is needed.
pub struct LocalBus<K: BusKind> {
    subscribers: HashMap<Identity, crossfire::AsyncTx<crossfire::spsc::Array<K>>>,
}

impl<K: BusKind> std::fmt::Debug for LocalBus<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalBus")
            .field("subscribers", &self.subscribers.len())
            .finish()
    }
}

impl<K: BusKind> LocalBus<K> {
    /// Blocking overflow cannot be implemented inline without blocking the UI.
    pub fn new() -> Result<Self> {
        if K::OVERFLOW_POLICY == OverflowPolicy::Block {
            return Err(Error::LocalBlockingPolicy);
        }
        Ok(Self {
            subscribers: HashMap::new(),
        })
    }

    /// Register synchronously before publishing. Reusing an identity closes its old queue.
    pub fn subscribe(&mut self, identity: Identity) -> BusReceiverAsync<K> {
        let (tx, rx) = crossfire::spsc::bounded_async(K::CHANNEL_CAPACITY);
        self.subscribers.insert(identity, tx);
        rx
    }

    pub fn unsubscribe(&mut self, identity: Identity) -> bool {
        self.subscribers.remove(&identity).is_some()
    }

    /// Fan out without waiting. Full queues follow `K::OVERFLOW_POLICY` exactly
    /// as on the threaded bus: drop the newest event or disconnect the laggard.
    /// An owner with no subscribers is still open; publishing is a no-op.
    pub fn publish(&mut self, event: K) {
        self.subscribers
            .retain(|_, tx| match tx.try_send(event.clone()) {
                Ok(()) => true,
                Err(crossfire::TrySendError::Disconnected(_)) => false,
                Err(crossfire::TrySendError::Full(_)) => {
                    K::OVERFLOW_POLICY == OverflowPolicy::DropNewest
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_protocol::{Slot, Ssrc};
    use lib_utils::test::{target_test, tokio_target_test};
    use std::sync::Arc;

    #[derive(Clone, Debug)]
    struct Event<const POLICY: u8>(Arc<String>);

    impl<const POLICY: u8> BusKind for Event<POLICY> {
        const CHANNEL_CAPACITY: usize = 1;
        const COMMAND_CAPACITY: usize = 1;
        const THREAD_PRIORITY: crate::Priority = crate::Priority::Highest;
        const OVERFLOW_POLICY: OverflowPolicy = match POLICY {
            1 => OverflowPolicy::DropNewest,
            2 => OverflowPolicy::Disconnect,
            _ => OverflowPolicy::Block,
        };
        type InnerCommand = ();
    }

    fn identity(n: u32) -> Identity {
        Identity(Ssrc(n), Slot(0))
    }

    #[tokio_target_test]
    async fn disconnect_isolates_laggard_and_preserves_shared_payload() {
        let mut bus = LocalBus::<Event<2>>::new().unwrap();
        let slow = bus.subscribe(identity(1));
        let fast = bus.subscribe(identity(2));
        let payload = Arc::new("event".to_owned());
        bus.publish(Event(Arc::clone(&payload)));
        assert!(Arc::ptr_eq(&fast.recv().await.unwrap().0, &payload));
        bus.publish(Event(Arc::clone(&payload)));
        assert!(Arc::ptr_eq(&fast.recv().await.unwrap().0, &payload));
        assert!(slow.recv().await.is_ok());
        assert_eq!(
            slow.try_recv().unwrap_err(),
            crossfire::TryRecvError::Disconnected
        );
        assert_eq!(bus.subscribers.len(), 1);
        drop(fast);
        bus.publish(Event(payload));
        assert!(bus.subscribers.is_empty());
    }

    #[target_test]
    fn drop_newest_replacement_unsubscribe_and_owner_drop() {
        let mut bus = LocalBus::<Event<1>>::new().unwrap();
        let rx = bus.subscribe(identity(1));
        bus.publish(Event(Arc::new("first".into())));
        bus.publish(Event(Arc::new("second".into())));
        assert_eq!(rx.try_recv().unwrap().0.as_str(), "first");
        let replacement = bus.subscribe(identity(1));
        assert_eq!(
            rx.try_recv().unwrap_err(),
            crossfire::TryRecvError::Disconnected
        );
        bus.publish(Event(Arc::new("third".into())));
        assert_eq!(replacement.try_recv().unwrap().0.as_str(), "third");
        assert!(bus.unsubscribe(identity(1)));
        assert_eq!(
            replacement.try_recv().unwrap_err(),
            crossfire::TryRecvError::Disconnected
        );
        let last = bus.subscribe(identity(2));
        drop(bus);
        assert_eq!(
            last.try_recv().unwrap_err(),
            crossfire::TryRecvError::Disconnected
        );
    }

    #[target_test]
    fn blocking_policy_is_rejected() {
        assert!(matches!(
            LocalBus::<Event<0>>::new(),
            Err(Error::LocalBlockingPolicy)
        ));
    }
}
