//! `IncomingVoice` — единственный владелец карты
//! `Identity → VoicePublisher` на соединение.
//!
//! `PublisherSender` не `Clone`, поэтому паблишер живёт здесь,
//! а не в `SourceCtx` координатора.

use rustc_hash::FxHashMap;
use tracing::debug;

use lib_protocol::Identity;
use lib_protocol::handler::Handler;
use lib_quic::bus::VoicePublisher;
use lib_quic::datagram::{DatagramReceiver, ReceivedDatagram};

use crate::sfu::channel::{OwnedCmdRx, OwnedCommand};
use crate::{Error, Result};

pub enum IncomingMessage {
    Datagram(ReceivedDatagram),
    Command(OwnedCommand),
}

pub struct IncomingVoice {
    receiver: DatagramReceiver,
    command_rx: crate::sfu::channel::OwnedCmdRxAsync,
    publishers: FxHashMap<Identity, VoicePublisher>,
}

impl IncomingVoice {
    pub fn new(receiver: DatagramReceiver, command_rx: OwnedCmdRx) -> Self {
        Self {
            receiver,
            command_rx: command_rx.into_async(),
            publishers: FxHashMap::default(),
        }
    }
}

impl Handler for IncomingVoice {
    type Message = IncomingMessage;
    type Error = Error;

    async fn handle(&mut self, msg: IncomingMessage) -> Result<bool> {
        match msg {
            IncomingMessage::Datagram(d) => {
                let Some(publisher) = self.publishers.get(&d.identity) else {
                    debug!(identity = %d.identity, "unowned voice datagram, dropping");
                    return Ok(false);
                };
                let _ = publisher.publish(d);
                Ok(false)
            }
            IncomingMessage::Command(OwnedCommand::Add {
                identity,
                publisher,
            }) => {
                self.publishers.insert(identity, publisher);
                Ok(false)
            }
            IncomingMessage::Command(OwnedCommand::Remove { identity }) => {
                self.publishers.remove(&identity);
                Ok(false)
            }
        }
    }

    async fn receive(&mut self) -> Result<Option<IncomingMessage>> {
        tokio::select! {
            dgram = self.receiver.receive() => {
                Ok(dgram.map(IncomingMessage::Datagram))
            }
            cmd = self.command_rx.recv() => match cmd {
                Ok(c)  => Ok(Some(IncomingMessage::Command(c))),
                Err(_) => Ok(None),
            },
        }
    }

    fn display_name() -> &'static str {
        "IncomingVoice"
    }
}
