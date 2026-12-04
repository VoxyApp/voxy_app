//! Микрошина одного паблишера: принимает данные и команды, рассылает
//! данные всем своим подписчикам.

use lib_utils::thread;
use std::collections::HashMap;

use crossfire::select::{Multiplex, Mux};
use lib_protocol::Identity;
use lib_protocol::handler::HandlerSync;
use lib_thread::set_thread_priority;
use tracing::{debug, error, info, info_span, trace, warn};

use crate::channels::{BusReceiver, BusSender};
use crate::command::{ControlCommand, PublisherCommand};
use crate::error::{Error, Result};
use crate::kind::{BusKind, OverflowPolicy};

/// Публичный хэндл паблишера.
///
/// Два независимых SPSC-канала в мультиплексоре:
/// - `data_tx` — низкий вес, туда идёт payload;
/// - `command_tx` — высокий вес, туда идут пользовательские команды.
pub struct PublisherSender<K: BusKind> {
    data_tx: crossfire::Tx<Mux<crossfire::spsc::Array<PublisherCommand<K>>>>,
    command_tx: crossfire::Tx<Mux<crossfire::spsc::Array<PublisherCommand<K>>>>,
}

impl<K: BusKind> PublisherSender<K> {
    /// Convert both existing queues to Crossfire's async senders without replacing them.
    pub fn into_async(self) -> PublisherSenderAsync<K> {
        PublisherSenderAsync {
            data_tx: self.data_tx.into_async(),
            command_tx: self.command_tx.into_async(),
        }
    }

    /// Never wait for capacity; the error retains the original event.
    pub fn try_publish(&self, data: K) -> std::result::Result<(), crossfire::TrySendError<K>> {
        self.data_tx
            .try_send(PublisherCommand::Data(data))
            .map_err(data_error)
    }

    /// Never wait for command capacity; the error retains the original command.
    pub fn try_send_command(
        &self,
        cmd: K::InnerCommand,
    ) -> std::result::Result<(), crossfire::TrySendError<K::InnerCommand>> {
        self.command_tx
            .try_send(PublisherCommand::Control(ControlCommand::Custom(cmd)))
            .map_err(command_error)
    }

    /// Опубликовать данные всем подписчикам.
    pub fn publish(
        &self,
        data: K,
    ) -> std::result::Result<(), crossfire::SendError<PublisherCommand<K>>> {
        // trace!("publish");
        self.data_tx.send(PublisherCommand::Data(data))
    }

    /// Отправить внутреннюю команду конкретной шины.
    pub fn send_command(
        &self,
        cmd: K::InnerCommand,
    ) -> std::result::Result<(), crossfire::SendError<PublisherCommand<K>>> {
        trace!("send_command");
        self.command_tx
            .send(PublisherCommand::Control(ControlCommand::Custom(cmd)))
    }
}

/// Async ingress to the same weighted queues as [`PublisherSender`].
/// Conversion preserves queued events and does not spawn a forwarding task.
pub struct PublisherSenderAsync<K: BusKind> {
    data_tx: crossfire::AsyncTx<Mux<crossfire::spsc::Array<PublisherCommand<K>>>>,
    command_tx: crossfire::AsyncTx<Mux<crossfire::spsc::Array<PublisherCommand<K>>>>,
}

impl<K: BusKind> PublisherSenderAsync<K> {
    pub async fn publish(&self, data: K) -> std::result::Result<(), crossfire::SendError<K>>
    where
        K: Unpin,
        K::InnerCommand: Unpin,
    {
        self.data_tx
            .send(PublisherCommand::Data(data))
            .await
            .map_err(|e| crossfire::SendError(take_data(e.0)))
    }

    pub async fn send_command(
        &self,
        cmd: K::InnerCommand,
    ) -> std::result::Result<(), crossfire::SendError<K::InnerCommand>>
    where
        K: Unpin,
        K::InnerCommand: Unpin,
    {
        self.command_tx
            .send(PublisherCommand::Control(ControlCommand::Custom(cmd)))
            .await
            .map_err(|e| crossfire::SendError(take_command(e.0)))
    }

    pub fn try_publish(&self, data: K) -> std::result::Result<(), crossfire::TrySendError<K>> {
        self.data_tx
            .try_send(PublisherCommand::Data(data))
            .map_err(data_error)
    }

    pub fn try_send_command(
        &self,
        cmd: K::InnerCommand,
    ) -> std::result::Result<(), crossfire::TrySendError<K::InnerCommand>> {
        self.command_tx
            .try_send(PublisherCommand::Control(ControlCommand::Custom(cmd)))
            .map_err(command_error)
    }
}

fn take_data<K: BusKind>(command: PublisherCommand<K>) -> K {
    match command {
        PublisherCommand::Data(data) => data,
        _ => unreachable!("data ingress only sends data"),
    }
}

fn take_command<K: BusKind>(command: PublisherCommand<K>) -> K::InnerCommand {
    match command {
        PublisherCommand::Control(ControlCommand::Custom(cmd)) => cmd,
        _ => unreachable!("custom command ingress only sends custom commands"),
    }
}

fn map_try_error<T, U>(
    error: crossfire::TrySendError<T>,
    map: impl FnOnce(T) -> U,
) -> crossfire::TrySendError<U> {
    match error {
        crossfire::TrySendError::Full(value) => crossfire::TrySendError::Full(map(value)),
        crossfire::TrySendError::Disconnected(value) => {
            crossfire::TrySendError::Disconnected(map(value))
        }
    }
}

fn data_error<K: BusKind>(
    error: crossfire::TrySendError<PublisherCommand<K>>,
) -> crossfire::TrySendError<K> {
    map_try_error(error, take_data)
}

fn command_error<K: BusKind>(
    error: crossfire::TrySendError<PublisherCommand<K>>,
) -> crossfire::TrySendError<K::InnerCommand> {
    map_try_error(error, take_command)
}

/// Внутренний хэндл микрошины. Используется координатором.
pub struct PublisherHandle<K: BusKind> {
    identity: Identity,
    handle: Option<thread::JoinHandle<()>>,
    control_tx: crossfire::Tx<Mux<crossfire::spsc::Array<PublisherCommand<K>>>>,
}

impl<K: BusKind> PublisherHandle<K> {
    pub fn identity(&self) -> Identity {
        self.identity
    }

    pub fn add_subscriber(
        &self,
        identity: Identity,
        response_tx: crossfire::oneshot::TxOneshot<Result<BusReceiver<K>>>,
    ) {
        trace!(sub_identity = ?identity, "enqueue AddSubscriber");
        if self
            .control_tx
            .send(PublisherCommand::Control(ControlCommand::AddSubscriber {
                identity,
                response_tx,
            }))
            .is_err()
        {
            warn!(
                sub_identity = ?identity,
                "AddSubscriber send failed, channel closed",
            );
        }
    }

    pub fn remove_subscriber(&self, identity: Identity) {
        trace!(sub_identity = ?identity, "enqueue RemoveSubscriber");
        if self
            .control_tx
            .send(PublisherCommand::Control(
                ControlCommand::RemoveSubscriber { identity },
            ))
            .is_err()
        {
            warn!(
                sub_identity = ?identity,
                "RemoveSubscriber send failed, channel closed",
            );
        }
    }

    pub fn stop(&mut self) {
        debug!("stopping");

        if self
            .control_tx
            .send(PublisherCommand::Control(ControlCommand::Shutdown))
            .is_err()
        {
            warn!("Shutdown send failed, channel already closed");
        }

        if let Some(handle) = self.handle.take() {
            if handle.join().is_err() {
                error!("thread join failed (panic?)");
            } else {
                debug!("thread joined");
            }
        }
    }
}

/// Сама микрошина (живёт в отдельном потоке).
pub struct Publisher<K: BusKind> {
    mux: Multiplex<crossfire::spsc::Array<PublisherCommand<K>>>,
    subscribers: HashMap<Identity, BusSender<K>>,
}

impl<K: BusKind> Publisher<K> {
    pub fn spawn(identity: Identity) -> (PublisherHandle<K>, PublisherSender<K>) {
        let mut mux = Multiplex::<crossfire::spsc::Array<PublisherCommand<K>>>::new();

        // 1. Данные: низкий вес.
        let data_tx = mux.bounded_tx_with_weight(K::CHANNEL_CAPACITY, K::DATA_WEIGHT);

        // 2. Пользовательские команды: высокий вес.
        let command_tx = mux.bounded_tx_with_weight(K::COMMAND_CAPACITY, K::COMMAND_WEIGHT);

        // 3. Внутренние команды координатора: высокий вес.
        let control_tx = mux.bounded_tx_with_weight(K::COMMAND_CAPACITY, K::COMMAND_WEIGHT);

        let publisher = Publisher {
            mux,
            subscribers: HashMap::new(),
        };

        let thread_handle = thread::spawn(move || {
            let span = info_span!("publisher", identity = ?identity, scope = "worker");
            let _enter = span.enter();

            info!(
                data_weight = K::DATA_WEIGHT,
                command_weight = K::COMMAND_WEIGHT,
                capacity = K::CHANNEL_CAPACITY,
                "thread started",
            );
            set_thread_priority(K::THREAD_PRIORITY);
            publisher.run_loop();
            info!("thread stopped");
        });

        debug!("handle created");

        let handle = PublisherHandle {
            identity,
            handle: Some(thread_handle),
            control_tx,
        };

        let sender = PublisherSender {
            data_tx,
            command_tx,
        };

        (handle, sender)
    }
}

impl<K: BusKind> HandlerSync for Publisher<K> {
    type Error = Error;
    type Message = PublisherCommand<K>;

    fn handle(&mut self, message: Self::Message) -> Result<bool> {
        match message {
            PublisherCommand::Control(cmd) => match cmd {
                ControlCommand::Shutdown => {
                    debug!(subscribers = self.subscribers.len(), "shutdown requested",);
                    return Ok(true);
                }

                ControlCommand::AddSubscriber {
                    identity,
                    response_tx,
                } => {
                    let (tx, rx) = crossfire::spsc::bounded_blocking(K::CHANNEL_CAPACITY);

                    let replaced = self.subscribers.insert(identity, tx).is_some();
                    if replaced {
                        warn!(
                            sub_identity = ?identity,
                            "subscriber replaced (already existed)",
                        );
                    } else {
                        debug!(
                            sub_identity = ?identity,
                            total = self.subscribers.len(),
                            "subscriber added",
                        );
                    }

                    response_tx.send(Ok(rx))
                }

                ControlCommand::RemoveSubscriber { identity } => {
                    if self.subscribers.remove(&identity).is_some() {
                        debug!(
                            sub_identity = ?identity,
                            total = self.subscribers.len(),
                            "subscriber removed",
                        );
                    } else {
                        warn!(
                            sub_identity = ?identity,
                            "RemoveSubscriber: not found",
                        );
                    }
                }

                ControlCommand::Custom(_) => {
                    // Ничего не делаем; пользовательская команда долетела до шины.
                    // Если нужен хук — логика добавляется здесь.
                    trace!("custom command received (no handler)");
                }
            },

            PublisherCommand::Data(payload) => {
                self.subscribers.retain(|_, sub| match K::OVERFLOW_POLICY {
                    OverflowPolicy::Block => sub.send(payload.clone()).is_ok(),
                    policy => match sub.try_send(payload.clone()) {
                        Ok(()) => true,
                        Err(crossfire::TrySendError::Disconnected(_)) => false,
                        Err(crossfire::TrySendError::Full(_)) => {
                            policy == OverflowPolicy::DropNewest
                        }
                    },
                });
            }
        }

        Ok(false)
    }

    fn receive(&mut self) -> Result<Option<Self::Message>> {
        match self.mux.recv() {
            Ok(msg) => Ok(Some(msg)),
            Err(_) => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_protocol::{Slot, Ssrc};
    use lib_thread::Priority;
    use std::convert::Infallible;
    use std::sync::Arc;

    use lib_utils::test::{target_test, tokio_target_test};

    #[derive(Clone, Debug)]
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

    #[tokio_target_test]
    async fn sender_conversion_preserves_queue_and_owned_errors() {
        let mut mux = Multiplex::new();
        let data_tx = mux.bounded_tx_with_weight(1, 1);
        let command_tx = mux.bounded_tx_with_weight(1, 256);
        let sender = PublisherSender::<Event<2>> {
            data_tx,
            command_tx,
        };
        let first = Arc::new("first".to_owned());
        let second = Arc::new("second".to_owned());
        assert!(sender.try_publish(Event(Arc::clone(&first))).is_ok());
        match sender.try_publish(Event(Arc::clone(&second))) {
            Err(crossfire::TrySendError::Full(event)) => assert!(Arc::ptr_eq(&event.0, &second)),
            _ => panic!("expected owned Full"),
        }
        let sender = sender.into_async();
        assert!(
            matches!(mux.try_recv(), Ok(PublisherCommand::Data(event)) if Arc::ptr_eq(&event.0, &first))
        );
        sender.publish(Event(Arc::clone(&second))).await.unwrap();
        assert!(
            matches!(mux.try_recv(), Ok(PublisherCommand::Data(event)) if Arc::ptr_eq(&event.0, &second))
        );
        drop(mux);
        match sender.try_publish(Event(Arc::clone(&first))) {
            Err(crossfire::TrySendError::Disconnected(event)) => {
                assert!(Arc::ptr_eq(&event.0, &first))
            }
            _ => panic!("expected owned Disconnected"),
        }
    }

    #[target_test]
    fn commands_return_owned_full_and_disconnected() {
        #[derive(Clone)]
        struct Kind;
        impl BusKind for Kind {
            const CHANNEL_CAPACITY: usize = 1;
            const COMMAND_CAPACITY: usize = 1;
            const THREAD_PRIORITY: Priority = Priority::Highest;
            type InnerCommand = String;
        }
        let mut mux = Multiplex::new();
        let sender = PublisherSender::<Kind> {
            data_tx: mux.bounded_tx_with_weight(1, 1),
            command_tx: mux.bounded_tx_with_weight(1, 256),
        };
        assert!(sender.try_send_command("first".into()).is_ok());
        assert!(
            matches!(sender.try_send_command("full".into()), Err(crossfire::TrySendError::Full(cmd)) if cmd == "full")
        );
        let sender = sender.into_async();
        assert!(
            matches!(sender.try_send_command("async full".into()), Err(crossfire::TrySendError::Full(cmd)) if cmd == "async full")
        );
        drop(mux);
        assert!(
            matches!(sender.try_send_command("closed".into()), Err(crossfire::TrySendError::Disconnected(cmd)) if cmd == "closed")
        );
    }

    fn publisher<const P: u8>() -> Publisher<Event<P>> {
        Publisher {
            mux: Multiplex::new(),
            subscribers: HashMap::new(),
        }
    }

    fn subscribe<const P: u8>(p: &mut Publisher<Event<P>>, n: u32) -> BusReceiver<Event<P>> {
        let (tx, rx) = crossfire::spsc::bounded_blocking(1);
        p.subscribers.insert(Identity(Ssrc(n), Slot(0)), tx);
        rx
    }

    #[target_test]
    fn disconnect_isolates_a_slow_subscriber_and_preserves_shared_payload() {
        let mut p = publisher::<2>();
        let slow = subscribe(&mut p, 1);
        let fast = subscribe(&mut p, 2);
        let payload = Arc::new(String::from("shared payload"));
        p.handle(PublisherCommand::Data(Event(Arc::clone(&payload))))
            .unwrap();
        assert!(Arc::ptr_eq(&fast.try_recv().unwrap().0, &payload));
        p.handle(PublisherCommand::Data(Event(Arc::clone(&payload))))
            .unwrap();
        assert_eq!(p.subscribers.len(), 1);
        assert!(Arc::ptr_eq(&fast.try_recv().unwrap().0, &payload));
        assert!(slow.try_recv().is_ok());
        assert!(matches!(
            slow.try_recv(),
            Err(crossfire::TryRecvError::Disconnected)
        ));
    }

    #[target_test]
    fn drop_newest_keeps_the_subscription_and_buffered_event() {
        let mut p = publisher::<1>();
        let rx = subscribe(&mut p, 1);
        p.handle(PublisherCommand::Data(Event(Arc::new("first".into()))))
            .unwrap();
        p.handle(PublisherCommand::Data(Event(Arc::new("second".into()))))
            .unwrap();
        assert_eq!(p.subscribers.len(), 1);
        assert_eq!(rx.try_recv().unwrap().0.as_str(), "first");
        p.handle(PublisherCommand::Data(Event(Arc::new("third".into()))))
            .unwrap();
        assert_eq!(rx.try_recv().unwrap().0.as_str(), "third");
    }

    #[target_test]
    fn dropped_receiver_is_removed_without_stopping_the_publisher() {
        let mut p = publisher::<2>();
        drop(subscribe(&mut p, 1));
        assert!(
            !p.handle(PublisherCommand::Data(Event(Arc::new("event".into()))))
                .unwrap()
        );
        assert!(p.subscribers.is_empty());
    }

    #[target_test]
    fn default_policy_preserves_existing_blocking_semantics() {
        assert_eq!(
            <Event<0> as BusKind>::OVERFLOW_POLICY,
            OverflowPolicy::Block
        );
        let mut p = publisher::<0>();
        let rx = subscribe(&mut p, 1);
        p.handle(PublisherCommand::Data(Event(Arc::new("event".into()))))
            .unwrap();
        assert_eq!(rx.try_recv().unwrap().0.as_str(), "event");
        drop(rx);
        p.handle(PublisherCommand::Data(Event(Arc::new("closed".into()))))
            .unwrap();
        assert!(p.subscribers.is_empty());
    }
}
