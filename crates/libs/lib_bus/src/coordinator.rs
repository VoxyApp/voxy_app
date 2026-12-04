//! Верхний координатор: роутит Add/Remove/Shutdown и держит паблишеров.

use crossfire::oneshot::RxOneshot;
use lib_utils::thread;
use std::collections::HashMap;

use lib_protocol::Identity;
use lib_protocol::handler::HandlerSync;
use lib_thread::{Priority, set_thread_priority};
use tracing::{debug, error, info, info_span, trace, warn};

use crate::channels::BusReceiver;
use crate::command::BusCommand;
use crate::error::{Error, Result};
use crate::kind::BusKind;
use crate::publisher::{Publisher, PublisherHandle, PublisherSender};

/// Клонируемый хэндл верхнего уровня.
///
/// Верхний уровень честно multi-producer: несколько подсистем могут
/// добавлять/удалять паблишеров и подписчиков одновременно.
#[derive(Clone)]
pub struct BusSender<K: BusKind> {
    command_tx: crossfire::MTx<crossfire::mpsc::Array<BusCommand<K>>>,
}

impl<K: BusKind> BusSender<K> {
    pub fn sender(&self) -> BusSender<K> {
        self.clone()
    }

    /// Enqueue a coordinator command without waiting; the error retains the command.
    pub fn try_send_control(
        &self,
        command: BusCommand<K>,
    ) -> std::result::Result<(), crossfire::TrySendError<BusCommand<K>>> {
        self.command_tx.try_send(command)
    }

    pub fn try_shutdown(&self) -> std::result::Result<(), crossfire::TrySendError<BusCommand<K>>> {
        self.try_send_control(BusCommand::Shutdown)
    }

    pub fn try_remove_publisher(
        &self,
        identity: Identity,
    ) -> std::result::Result<(), crossfire::TrySendError<BusCommand<K>>> {
        self.try_send_control(BusCommand::RemovePublisher { identity })
    }

    pub fn shutdown(self) {
        trace!("sender sent Shutdown command");
        if self.command_tx.send(BusCommand::Shutdown).is_err() {
            warn!("Shutdown send failed, coordinator already closed");
        }
    }

    fn add_publisher_inner(
        &self,
        identity: Identity,
    ) -> Result<RxOneshot<Result<PublisherSender<K>>>> {
        debug!(identity = ?identity, "add_publisher request");

        let (tx, rx) = crossfire::oneshot::oneshot();

        if self
            .command_tx
            .send(BusCommand::AddPublisher {
                identity,
                response_tx: tx,
            })
            .is_err()
        {
            warn!(identity = ?identity, "AddPublisher send failed, channel closed");
            return Err(Error::ChannelClosed);
        }

        Ok(rx)
    }

    pub async fn add_publisher_async(&self, identity: Identity) -> Result<PublisherSender<K>> {
        let (tx, rx) = crossfire::oneshot::oneshot();
        self.command_tx
            .clone()
            .into_async()
            .send(BusCommand::AddPublisher {
                identity,
                response_tx: tx,
            })
            .await
            .map_err(|_| Error::ChannelClosed)?;

        match rx.recv_async().await {
            Ok(result) => {
                debug!(identity = ?identity, "add_publisher response received");
                result
            }
            Err(_) => {
                warn!(identity = ?identity, "AddPublisher response dropped");
                Err(Error::ChannelClosed)
            }
        }
    }

    pub fn add_publisher(&self, identity: Identity) -> Result<PublisherSender<K>> {
        let rx = self.add_publisher_inner(identity)?;

        match rx.recv() {
            Ok(result) => {
                debug!(identity = ?identity, "add_publisher response received");
                result
            }
            Err(_) => {
                warn!(identity = ?identity, "AddPublisher response dropped");
                Err(Error::ChannelClosed)
            }
        }
    }

    pub fn remove_publisher(&self, identity: Identity) -> Result<()> {
        debug!(identity = ?identity, "remove_publisher request");
        if self
            .command_tx
            .send(BusCommand::RemovePublisher { identity })
            .is_err()
        {
            warn!(identity = ?identity, "RemovePublisher send failed, channel closed");
            return Err(Error::ChannelClosed);
        }
        Ok(())
    }

    fn add_subscriber_inner(
        &self,
        pub_identity: Identity,
        sub_identity: Identity,
    ) -> Result<RxOneshot<Result<BusReceiver<K>>>> {
        debug!(
            pub_identity = ?pub_identity,
            sub_identity = ?sub_identity,
            "add_subscriber request",
        );

        let (tx, rx) = crossfire::oneshot::oneshot();

        if self
            .command_tx
            .send(BusCommand::AddSubscriber {
                pub_identity,
                sub_identity,
                response_tx: tx,
            })
            .is_err()
        {
            warn!(
                pub_identity = ?pub_identity,
                sub_identity = ?sub_identity,
                "AddSubscriber send failed, channel closed",
            );
            return Err(Error::ChannelClosed);
        }

        Ok(rx)
    }

    pub fn add_subscriber(
        &self,
        pub_identity: Identity,
        sub_identity: Identity,
    ) -> Result<BusReceiver<K>> {
        let rx = self.add_subscriber_inner(pub_identity, sub_identity)?;

        match rx.recv() {
            Ok(result) => {
                debug!(
                    pub_identity = ?pub_identity,
                    sub_identity = ?sub_identity,
                    "add_subscriber response received",
                );
                result
            }
            Err(_) => {
                warn!(
                    pub_identity = ?pub_identity,
                    sub_identity = ?sub_identity,
                    "AddSubscriber response dropped",
                );
                Err(Error::ChannelClosed)
            }
        }
    }

    pub async fn add_subscriber_async(
        &self,
        pub_identity: Identity,
        sub_identity: Identity,
    ) -> Result<BusReceiver<K>> {
        let (tx, rx) = crossfire::oneshot::oneshot();
        self.command_tx
            .clone()
            .into_async()
            .send(BusCommand::AddSubscriber {
                pub_identity,
                sub_identity,
                response_tx: tx,
            })
            .await
            .map_err(|_| Error::ChannelClosed)?;

        match rx.recv_async().await {
            Ok(result) => {
                debug!(
                    pub_identity = ?pub_identity,
                    sub_identity = ?sub_identity,
                    "add_subscriber response received",
                );
                result
            }
            Err(_) => {
                warn!(
                    pub_identity = ?pub_identity,
                    sub_identity = ?sub_identity,
                    "AddSubscriber response dropped",
                );
                Err(Error::ChannelClosed)
            }
        }
    }

    pub fn try_remove_subscriber(
        &self,
        pub_identity: Identity,
        sub_identity: Identity,
    ) -> std::result::Result<(), crossfire::TrySendError<BusCommand<K>>> {
        self.try_send_control(BusCommand::RemoveSubscriber {
            pub_identity,
            sub_identity,
        })
    }

    pub fn remove_subscriber(&self, pub_identity: Identity, sub_identity: Identity) -> Result<()> {
        debug!(
            pub_identity = ?pub_identity,
            sub_identity = ?sub_identity,
            "remove_subscriber request",
        );
        if self
            .command_tx
            .send(BusCommand::RemoveSubscriber {
                pub_identity,
                sub_identity,
            })
            .is_err()
        {
            warn!(
                pub_identity = ?pub_identity,
                sub_identity = ?sub_identity,
                "RemoveSubscriber send failed, channel closed",
            );
            return Err(Error::ChannelClosed);
        }
        Ok(())
    }
}

/// Владелец шины. Держит join-handle.
pub struct BusHandler<K: BusKind> {
    handle: Option<thread::JoinHandle<()>>,
    sender: BusSender<K>,
}

impl<K: BusKind> BusHandler<K> {
    pub fn sender(&self) -> BusSender<K> {
        self.sender.sender()
    }

    pub async fn add_publisher_async(&self, identity: Identity) -> Result<PublisherSender<K>> {
        self.sender.add_publisher_async(identity).await
    }

    pub fn add_publisher(&self, identity: Identity) -> Result<PublisherSender<K>> {
        self.sender.add_publisher(identity)
    }

    pub fn remove_publisher(&self, identity: Identity) -> Result<()> {
        self.sender.remove_publisher(identity)
    }

    pub async fn add_subscriber_async(
        &self,
        pub_identity: Identity,
        sub_identity: Identity,
    ) -> Result<BusReceiver<K>> {
        self.sender
            .add_subscriber_async(pub_identity, sub_identity)
            .await
    }

    pub fn add_subscriber(
        &self,
        pub_identity: Identity,
        sub_identity: Identity,
    ) -> Result<BusReceiver<K>> {
        self.sender.add_subscriber(pub_identity, sub_identity)
    }

    pub fn remove_subscriber(&self, pub_identity: Identity, sub_identity: Identity) -> Result<()> {
        self.sender.remove_subscriber(pub_identity, sub_identity)
    }

    pub fn shutdown(mut self) {
        debug!("handler shutdown (explicit)");
        self.sender.clone().shutdown();
        if let Some(handle) = self.handle.take() {
            if handle.join().is_err() {
                error!("coordinator thread join failed (panic?)");
            } else {
                debug!("coordinator thread joined");
            }
        }
    }
}

impl<K: BusKind> Drop for BusHandler<K> {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            debug!("drop, sending shutdown");
            self.sender.clone().shutdown();
            if handle.join().is_err() {
                error!("coordinator thread join failed in Drop");
            }
        }
    }
}

/// Сам координатор (живёт в отдельном потоке).
pub struct Bus<K: BusKind> {
    command_rx: crossfire::Rx<crossfire::mpsc::Array<BusCommand<K>>>,
    publishers: HashMap<Identity, PublisherHandle<K>>,
}

impl<K: BusKind> Bus<K> {
    pub fn spawn() -> BusHandler<K> {
        let (command_tx, command_rx) = crossfire::mpsc::bounded_blocking(128);

        let bus = Bus {
            command_rx,
            publishers: HashMap::new(),
        };

        let handle = thread::spawn(move || {
            let span = info_span!("bus");
            let _enter = span.enter();

            info!("coordinator thread started");
            set_thread_priority(Priority::Highest);
            bus.run_loop();
            info!("coordinator thread stopped");
        });

        BusHandler {
            handle: Some(handle),
            sender: BusSender { command_tx },
        }
    }
}

impl<K: BusKind> HandlerSync for Bus<K> {
    type Error = Error;
    type Message = BusCommand<K>;

    fn handle(&mut self, message: Self::Message) -> Result<bool> {
        match message {
            BusCommand::Shutdown => {
                debug!(
                    publishers = self.publishers.len(),
                    "coordinator stopping publishers",
                );
                for (identity, handle) in self.publishers.iter_mut() {
                    let span = info_span!("publisher", identity = ?identity);
                    let _enter = span.enter();
                    handle.stop();
                }
                return Ok(true);
            }

            BusCommand::AddPublisher {
                identity,
                response_tx,
            } => {
                if self.publishers.contains_key(&identity) {
                    warn!(identity = ?identity, "publisher already exists");
                    response_tx.send(Err(Error::PublisherAlreadyExists { identity }));
                    return Ok(false);
                }

                debug!(identity = ?identity, "spawning publisher");
                let (handle, sender) = Publisher::spawn(identity);
                self.publishers.insert(identity, handle);

                response_tx.send(Ok(sender))
            }

            BusCommand::RemovePublisher { identity } => match self.publishers.remove(&identity) {
                Some(mut handle) => {
                    let span = info_span!("publisher", identity = ?identity);
                    let _enter = span.enter();
                    debug!("removing publisher");
                    handle.stop();
                }
                None => {
                    warn!(identity = ?identity, "RemovePublisher: not found");
                }
            },

            BusCommand::AddSubscriber {
                pub_identity,
                sub_identity,
                response_tx,
            } => match self.publishers.get(&pub_identity) {
                Some(handle) => {
                    trace!(
                        pub_identity = ?pub_identity,
                        sub_identity = ?sub_identity,
                        "forwarding AddSubscriber to publisher",
                    );
                    handle.add_subscriber(sub_identity, response_tx);
                }
                None => {
                    warn!(
                        pub_identity = ?pub_identity,
                        sub_identity = ?sub_identity,
                        "AddSubscriber: publisher not found",
                    );
                    response_tx.send(Err(Error::PublisherNotFound {
                        identity: pub_identity,
                    }));
                }
            },

            BusCommand::RemoveSubscriber {
                pub_identity,
                sub_identity,
            } => match self.publishers.get(&pub_identity) {
                Some(handle) => {
                    trace!(
                        pub_identity = ?pub_identity,
                        sub_identity = ?sub_identity,
                        "forwarding RemoveSubscriber to publisher",
                    );
                    handle.remove_subscriber(sub_identity);
                }
                None => {
                    warn!(
                        pub_identity = ?pub_identity,
                        sub_identity = ?sub_identity,
                        "RemoveSubscriber: publisher not found",
                    );
                }
            },
        }

        Ok(false)
    }

    fn receive(&mut self) -> Result<Option<Self::Message>> {
        match self.command_rx.recv() {
            Ok(msg) => Ok(Some(msg)),
            Err(_) => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_protocol::{Slot, Ssrc};
    use lib_utils::test::target_test;
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
    };

    #[derive(Clone)]
    struct Event;
    impl BusKind for Event {
        const CHANNEL_CAPACITY: usize = 1;
        const COMMAND_CAPACITY: usize = 1;
        const THREAD_PRIORITY: Priority = Priority::Highest;
        type InnerCommand = ();
    }

    #[target_test]
    fn async_registration_yields_on_full_ingress_and_resumes() {
        let (command_tx, command_rx) = crossfire::mpsc::bounded_blocking(1);
        let sender = BusSender::<Event> { command_tx };
        assert!(sender.try_shutdown().is_ok());
        let identity = Identity(Ssrc(1), Slot(0));
        let mut cx = Context::from_waker(Waker::noop());
        let mut publisher = pin!(sender.add_publisher_async(identity));
        assert!(publisher.as_mut().poll(&mut cx).is_pending());
        assert!(
            matches!(sender.try_remove_publisher(identity), Err(crossfire::TrySendError::Full(BusCommand::RemovePublisher { identity: id })) if id == identity)
        );
        assert!(matches!(command_rx.try_recv(), Ok(BusCommand::Shutdown)));
        assert!(publisher.as_mut().poll(&mut cx).is_pending());
        match command_rx.try_recv() {
            Ok(BusCommand::AddPublisher { response_tx, .. }) => {
                response_tx.send(Err(Error::PublisherAlreadyExists { identity }))
            }
            _ => panic!("expected AddPublisher"),
        }
        assert!(matches!(
            publisher.as_mut().poll(&mut cx),
            Poll::Ready(Err(Error::PublisherAlreadyExists { .. }))
        ));

        assert!(sender.try_shutdown().is_ok());
        let mut subscriber = pin!(sender.add_subscriber_async(identity, identity));
        assert!(subscriber.as_mut().poll(&mut cx).is_pending());
        assert!(matches!(command_rx.try_recv(), Ok(BusCommand::Shutdown)));
        assert!(subscriber.as_mut().poll(&mut cx).is_pending());
        match command_rx.try_recv() {
            Ok(BusCommand::AddSubscriber { response_tx, .. }) => {
                response_tx.send(Err(Error::PublisherNotFound { identity }))
            }
            _ => panic!("expected AddSubscriber"),
        }
        assert!(matches!(
            subscriber.as_mut().poll(&mut cx),
            Poll::Ready(Err(Error::PublisherNotFound { .. }))
        ));
        drop(command_rx);
        assert!(matches!(
            sender.try_shutdown(),
            Err(crossfire::TrySendError::Disconnected(BusCommand::Shutdown))
        ));
    }
}
