from pathlib import Path
p = Path('../../libs/lib_bus/src/publisher.rs')
s = p.read_text(encoding='utf-8')
s += '''
#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;
    use std::sync::Arc;
    use lib_protocol::{Slot, Ssrc};
    use lib_thread::Priority;

    #[derive(Clone)]
    struct Event<const POLICY: u8>(Arc<String>);

    impl<const POLICY: u8> BusKind for Event<POLICY> {
        const CHANNEL_CAPACITY: usize = 1;
        const COMMAND_CAPACITY: usize = 4;
        const THREAD_PRIORITY: Priority = Priority::Highest;
        const OVERFLOW_POLICY: OverflowPolicy = match POLICY {
            1 => OverflowPolicy::DropNewest,
            2 => OverflowPolicy::Disconnect,
            _ => OverflowPolicy::Block,
        };
        type InnerCommand = Infallible;
    }

    fn publisher<const P: u8>() -> Publisher<Event<P>> {
        Publisher { mux: Multiplex::new(), subscribers: HashMap::new() }
    }

    fn subscribe<const P: u8>(p: &mut Publisher<Event<P>>, n: u32) -> BusReceiver<Event<P>> {
        let (tx, rx) = crossfire::spsc::bounded_blocking(1);
        p.subscribers.insert(Identity(Ssrc(n), Slot(0)), tx);
        rx
    }

    #[test]
    fn disconnect_isolates_a_slow_subscriber_and_preserves_shared_payload() {
        let mut p = publisher::<2>();
        let slow = subscribe(&mut p, 1);
        let fast = subscribe(&mut p, 2);
        let payload = Arc::new(String::from("shared payload"));
        p.handle(PublisherCommand::Data(Event(Arc::clone(&payload)))).unwrap();
        assert!(Arc::ptr_eq(&fast.try_recv().unwrap().0, &payload));
        p.handle(PublisherCommand::Data(Event(Arc::clone(&payload)))).unwrap();
        assert_eq!(p.subscribers.len(), 1);
        assert!(Arc::ptr_eq(&fast.try_recv().unwrap().0, &payload));
        assert!(slow.try_recv().is_ok());
        assert!(matches!(slow.try_recv(), Err(crossfire::TryRecvError::Disconnected)));
    }

    #[test]
    fn drop_newest_keeps_the_subscription_and_buffered_event() {
        let mut p = publisher::<1>();
        let rx = subscribe(&mut p, 1);
        p.handle(PublisherCommand::Data(Event(Arc::new("first".into())))).unwrap();
        p.handle(PublisherCommand::Data(Event(Arc::new("second".into())))).unwrap();
        assert_eq!(p.subscribers.len(), 1);
        assert_eq!(rx.try_recv().unwrap().0.as_str(), "first");
        p.handle(PublisherCommand::Data(Event(Arc::new("third".into())))).unwrap();
        assert_eq!(rx.try_recv().unwrap().0.as_str(), "third");
    }

    #[test]
    fn dropped_receiver_is_removed_without_stopping_the_publisher() {
        let mut p = publisher::<2>();
        drop(subscribe(&mut p, 1));
        assert!(!p.handle(PublisherCommand::Data(Event(Arc::new("event".into())))).unwrap());
        assert!(p.subscribers.is_empty());
    }

    #[test]
    fn default_policy_preserves_existing_blocking_semantics() {
        assert_eq!(<Event<0> as BusKind>::OVERFLOW_POLICY, OverflowPolicy::Block);
        let mut p = publisher::<0>();
        let rx = subscribe(&mut p, 1);
        p.handle(PublisherCommand::Data(Event(Arc::new("event".into())))).unwrap();
        assert_eq!(rx.try_recv().unwrap().0.as_str(), "event");
        drop(rx);
        p.handle(PublisherCommand::Data(Event(Arc::new("closed".into())))).unwrap();
        assert!(p.subscribers.is_empty());
    }
}
'''
p.write_text(s, encoding='utf-8')
