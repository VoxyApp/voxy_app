use crate::bus::AudioFrame;

use super::{Error, Result};
use crossfire::select::{Multiplex, Mux};
use lib_protocol::handler::HandlerSync;
use lib_quic::{Ssrc, datagram::Slot};
use std::{collections::HashMap, thread};
use vibraudio::thread::{Priority, set_thread_priority};

pub type AudioSender = crossfire::Tx<crossfire::spsc::Array<AudioFrame>>;
pub type AudioReceiver = crossfire::Rx<crossfire::spsc::Array<AudioFrame>>;

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub struct Identity(pub Ssrc, pub Slot);

impl Identity {
    pub const fn ssrc(&self) -> Ssrc {
        self.0
    }

    pub const fn slot(&self) -> Slot {
        self.1
    }

    pub const fn with_slot(mut self, slot: Slot) -> Self {
        self.1 = slot;
        self
    }

    pub const fn with_ssrc(mut self, ssrc: Ssrc) -> Self {
        self.0 = ssrc;
        self
    }
}

pub enum UltBusCommand {
    Shutdown,

    AddPublisher {
        identity: Identity,
        response_tx: crossfire::oneshot::TxOneshot<PubBusSender>,
    },

    RemovePublisher {
        identity: Identity,
    },

    AddSubscriber {
        pub_identity: Identity,
        sub_identity: Identity,
        response_tx: crossfire::oneshot::TxOneshot<AudioReceiver>,
    },

    RemoveSubscriber {
        pub_identity: Identity,
        sub_identity: Identity,
    },
}

#[derive(Clone)]
pub struct UltBusSender {
    command_tx: crossfire::MTx<crossfire::mpsc::Array<UltBusCommand>>,
}

impl UltBusSender {
    pub fn sender(&self) -> UltBusSender {
        self.clone()
    }

    fn shutdown(self) {
        _ = self.command_tx.send(UltBusCommand::Shutdown);
    }

    pub fn add_publisher(&self, identity: Identity) -> PubBusSender {
        let (tx, rx) = crossfire::oneshot::oneshot();

        _ = self.command_tx.send(UltBusCommand::AddPublisher {
            identity,
            response_tx: tx,
        });

        // todo add safe version with errors
        rx.recv().unwrap()
    }

    pub fn remove_publisher(&self, identity: Identity) {
        _ = self
            .command_tx
            .send(UltBusCommand::RemovePublisher { identity });
    }

    pub fn add_subscriber(&self, pub_identity: Identity, sub_identity: Identity) -> AudioReceiver {
        let (tx, rx) = crossfire::oneshot::oneshot();

        _ = self.command_tx.send(UltBusCommand::AddSubscriber {
            pub_identity,
            sub_identity,
            response_tx: tx,
        });

        rx.recv().unwrap()
    }

    pub fn remove_subscriber(&self, pub_identity: Identity, sub_identity: Identity) {
        _ = self.command_tx.send(UltBusCommand::RemoveSubscriber {
            pub_identity,
            sub_identity,
        });
    }
}

pub struct PubBusSender {
    tx: crossfire::Tx<Mux<crossfire::spsc::Array<PubBusCommand>>>,
}

impl PubBusSender {
    pub fn send_audio(
        &self,
        frame: AudioFrame,
    ) -> std::result::Result<(), crossfire::SendError<PubBusCommand>> {
        self.tx.send(PubBusCommand::Audio(frame))
    }

    #[allow(unused)]
    fn send_cmd(
        &self,
        cmd: InnerCommand,
    ) -> std::result::Result<(), crossfire::SendError<PubBusCommand>> {
        self.tx.send(PubBusCommand::Command(cmd))
    }
}

pub struct UltBusHandler {
    handle: thread::JoinHandle<()>,
    sender: UltBusSender,
}

impl UltBusHandler {
    pub fn sender(&self) -> UltBusSender {
        self.sender.sender()
    }

    pub fn add_publisher(&self, identity: Identity) -> PubBusSender {
        self.sender.add_publisher(identity)
    }

    pub fn remove_publisher(&self, identity: Identity) {
        self.sender.remove_publisher(identity);
    }

    pub fn add_subscriber(&self, pub_identity: Identity, sub_identity: Identity) -> AudioReceiver {
        self.sender.add_subscriber(pub_identity, sub_identity)
    }

    pub fn remove_subscriber(&self, pub_identity: Identity, sub_identity: Identity) {
        self.sender.remove_subscriber(pub_identity, sub_identity);
    }

    pub fn shutdown(self) {
        self.sender.shutdown();
        _ = self.handle.join();
    }
}

pub struct UltBus {
    command_rx: crossfire::Rx<crossfire::mpsc::Array<UltBusCommand>>,
    pub_handlers: HashMap<Identity, PubBusHandler>,
}

impl UltBus {
    pub fn spawn() -> UltBusHandler {
        let (command_tx, command_rx) = crossfire::mpsc::bounded_blocking(128);

        let bus = UltBus {
            command_rx,
            pub_handlers: HashMap::new(),
        };

        let handle = thread::spawn(move || {
            set_thread_priority(Priority::Highest);

            bus.run_loop();
        });

        UltBusHandler {
            handle,
            sender: UltBusSender { command_tx },
        }
    }
}

impl HandlerSync for UltBus {
    type Error = Error;
    type Message = UltBusCommand;

    fn handle(&mut self, message: Self::Message) -> Result<bool> {
        match message {
            UltBusCommand::Shutdown => {
                for handle in self.pub_handlers.values_mut() {
                    handle.stop();
                }

                return Ok(true);
            }

            UltBusCommand::AddPublisher {
                identity,
                response_tx,
            } => {
                let (handler, audio_tx) = PubBus::spawn(identity);

                self.pub_handlers.insert(identity, handler);

                _ = response_tx.send(PubBusSender { tx: audio_tx });
            }

            UltBusCommand::RemovePublisher { identity } => {
                if let Some(mut handler) = self.pub_handlers.remove(&identity) {
                    handler.stop();
                }
            }
            UltBusCommand::AddSubscriber {
                pub_identity,
                sub_identity,
                response_tx,
            } => {
                if let Some(handler) = self.pub_handlers.get(&pub_identity) {
                    handler.add_subscriber(sub_identity, response_tx);
                }
            }
            UltBusCommand::RemoveSubscriber {
                pub_identity,
                sub_identity,
            } => {
                if let Some(handler) = self.pub_handlers.get(&pub_identity) {
                    handler.remove_subscriber(sub_identity);
                }
            }
        }

        Ok(false)
    }

    fn receive(&mut self) -> Result<Option<Self::Message>> {
        match self.command_rx.recv() {
            Ok(message) => Ok(Some(message)),
            Err(_) => Ok(None),
        }
    }
}

pub enum InnerCommand {
    AddSubscriber {
        identity: Identity,
        response_tx: crossfire::oneshot::TxOneshot<AudioReceiver>,
    },

    RemoveSubscriber {
        identity: Identity,
    },

    Shutdown,
}

pub enum PubBusCommand {
    Command(InnerCommand),
    Audio(AudioFrame),
}

/// Subtask, that sends messages from one publisher to all its subscribers
pub struct PubBus {
    mux: Multiplex<crossfire::spsc::Array<PubBusCommand>>,

    subscribers: HashMap<Identity, AudioSender>,
}

pub struct PubBusHandler {
    #[allow(unused)]
    identity: Identity,
    handle: Option<thread::JoinHandle<()>>,
    cmd_tx: crossfire::Tx<Mux<crossfire::spsc::Array<PubBusCommand>>>,
}

impl PubBusHandler {
    pub fn add_subscriber(
        &self,
        identity: Identity,
        response_tx: crossfire::oneshot::TxOneshot<AudioReceiver>,
    ) {
        let _ = self
            .cmd_tx
            .send(PubBusCommand::Command(InnerCommand::AddSubscriber {
                identity,
                response_tx,
            }));
    }

    pub fn remove_subscriber(&self, identity: Identity) {
        let _ = self
            .cmd_tx
            .send(PubBusCommand::Command(InnerCommand::RemoveSubscriber {
                identity,
            }));
    }

    pub fn stop(&mut self) {
        _ = self
            .cmd_tx
            .send(PubBusCommand::Command(InnerCommand::Shutdown));

        if let Some(handle) = self.handle.take() {
            _ = handle.join();
        }
    }
}

impl PubBus {
    pub fn spawn(
        identity: Identity,
    ) -> (
        PubBusHandler,
        crossfire::Tx<Mux<crossfire::spsc::Array<PubBusCommand>>>,
    ) {
        let mut mux = crossfire::select::Multiplex::<crossfire::spsc::Array<PubBusCommand>>::new();

        // audio
        let audio_tx: crossfire::Tx<Mux<crossfire::spsc::Array<PubBusCommand>>> =
            mux.bounded_tx_with_weight(64, 1);
        // command with higher priority
        let command_tx: crossfire::Tx<Mux<crossfire::spsc::Array<PubBusCommand>>> =
            mux.bounded_tx_with_weight(10, 256);

        let pub_bus = PubBus {
            mux,
            subscribers: HashMap::new(),
        };

        let handle = thread::spawn(move || {
            set_thread_priority(Priority::Highest);

            pub_bus.run_loop();
        });

        (
            PubBusHandler {
                identity,
                handle: Some(handle),
                cmd_tx: command_tx,
            },
            audio_tx,
        )
    }
}

impl HandlerSync for PubBus {
    type Error = Error;
    type Message = PubBusCommand;

    fn handle(&mut self, message: Self::Message) -> Result<bool> {
        match message {
            PubBusCommand::Command(cmd) => match cmd {
                InnerCommand::Shutdown => return Ok(true),

                InnerCommand::AddSubscriber {
                    identity,
                    response_tx,
                } => {
                    let (audio_tx, audio_rx) = crossfire::spsc::bounded_blocking(256);

                    self.subscribers.insert(identity, audio_tx);

                    _ = response_tx.send(audio_rx);
                }
                InnerCommand::RemoveSubscriber { identity } => {
                    self.subscribers.remove(&identity);
                }
            },
            PubBusCommand::Audio(frame) => {
                // broadcast to all subs
                for sub in self.subscribers.values() {
                    let _ = sub.send(frame.clone());
                }
            }
        };

        Ok(false)
    }

    fn receive(&mut self) -> Result<Option<Self::Message>> {
        match self.mux.recv() {
            Ok(msg) => Ok(Some(msg)),
            Err(_) => Ok(None),
        }
    }
}
