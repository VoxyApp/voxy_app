//! `RoomCoordinator` — единственный владелец control-plane состояния комнаты.

use crate::sfu::channel::{
    OwnedCmdTx, OwnedCommand, RegisteredClient, RoomCmdRxAsync, RoomCommand,
};
use crate::{Error, Result};
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::RequestId;
use lib_protocol::{Identity, Slot, SourceKind, Ssrc};
use lib_quic::Session;
use lib_quic::bus::VoiceBusSender;
use lib_quic::datagram::Datagram;
use lib_services::voice_control::{
    ClientId, EventBusSender, EventPublisher, PeerInfo, RoomSnapshot, SourceInfo,
    VoiceControlCommand, VoiceControlEvent,
};
use rustc_hash::FxHashMap;
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

// ============================================================
// Константы
// ============================================================

pub const INTERNAL_SSRC: Ssrc = Ssrc(u32::MAX);
pub const ROOM_EVENTS_ID: Identity = Identity(INTERNAL_SSRC, Slot(0));

// ============================================================
// Конфигурация
// ============================================================

pub struct RoomConfig {
    pub max_sources_per_client: usize,
}

impl Default for RoomConfig {
    fn default() -> Self {
        Self {
            max_sources_per_client: 16,
        }
    }
}

// ============================================================
// RoomCoordinator
// ============================================================

pub struct RoomCoordinator {
    command_rx: RoomCmdRxAsync,
    voice_bus: VoiceBusSender,
    event_bus: EventBusSender,
    event_publisher: EventPublisher,
    clients: FxHashMap<ClientId, ClientCtx>,
    sources: FxHashMap<Identity, SourceCtx>,
    next_ssrc: FxHashMap<SourceKind, u32>,
    next_sink: u16,
    config: RoomConfig,
}

struct ClientCtx {
    display_name: String,
    session: Session,
    owned_cmd_tx: OwnedCmdTx,
    event_sink: Identity,
    owned: FxHashMap<u64, Identity>,
    outgoing: FxHashMap<Identity, OutgoingCtx>,
}

struct SourceCtx {
    owner: ClientId,
    kind: SourceKind,
    label: String,
    // publisher здесь НЕ хранится — он перемещён в IncomingVoice
}

struct OutgoingCtx {
    sink: Identity,
    task: JoinHandle<()>,
}

impl RoomCoordinator {
    pub fn new(
        command_rx: RoomCmdRxAsync,
        voice_bus: VoiceBusSender,
        event_bus: EventBusSender,
        event_publisher: EventPublisher,
        config: RoomConfig,
    ) -> Self {
        Self {
            command_rx,
            voice_bus,
            event_bus,
            event_publisher,
            clients: FxHashMap::default(),
            sources: FxHashMap::default(),
            next_ssrc: FxHashMap::default(),
            next_sink: 1,
            config,
        }
    }

    fn next_sink_slot(&mut self) -> Result<Slot> {
        if self.next_sink == 0 {
            return Err(Error::Internal("sink slot overflow".into()));
        }
        let slot = Slot(self.next_sink);
        self.next_sink = self.next_sink.wrapping_add(1);
        Ok(slot)
    }

    fn broadcast(&self, evt: VoiceControlEvent) {
        let _ = self.event_publisher.publish(evt);
    }

    // ========================================================
    // register / unregister
    // ========================================================

    async fn do_register_client(
        &mut self,
        client_id: ClientId,
        display_name: String,
        session: Session,
        owned_cmd_tx: OwnedCmdTx,
    ) -> Result<RegisteredClient> {
        let snapshot = RoomSnapshot {
            peers: self
                .clients
                .iter()
                .map(|(id, c)| PeerInfo {
                    client_id: *id,
                    display_name: c.display_name.clone(),
                })
                .collect(),
            sources: self
                .sources
                .iter()
                .map(|(id, s)| SourceInfo {
                    identity: *id,
                    owner: s.owner,
                    kind: s.kind,
                    label: s.label.clone(),
                })
                .collect(),
        };

        let sink = Identity(INTERNAL_SSRC, self.next_sink_slot()?);
        let event_stream = self
            .event_bus
            .add_subscriber_async(ROOM_EVENTS_ID, sink)
            .await?;

        self.clients.insert(
            client_id,
            ClientCtx {
                display_name,
                session,
                owned_cmd_tx,
                event_sink: sink,
                owned: FxHashMap::default(),
                outgoing: FxHashMap::default(),
            },
        );

        info!(%client_id, "client registered");
        Ok(RegisteredClient {
            snapshot,
            event_stream: event_stream.into_async(),
        })
    }

    fn do_unregister_client(&mut self, client_id: ClientId) {
        let Some(client) = self.clients.remove(&client_id) else {
            return;
        };

        for (source, out) in client.outgoing {
            out.task.abort();
            self.voice_bus.remove_subscriber(source, out.sink).ok();
            self.broadcast(VoiceControlEvent::Unsubscribed {
                subscriber: client_id,
                source,
            });
        }

        self.event_bus
            .remove_subscriber(ROOM_EVENTS_ID, client.event_sink)
            .ok();

        for (_, identity) in client.owned {
            if self.sources.remove(&identity).is_some() {
                self.voice_bus.remove_publisher(identity).ok();
                self.broadcast(VoiceControlEvent::SourceRemoved { identity });
            }
        }

        info!(%client_id, "client unregistered");
    }

    // ========================================================
    // dispatch
    // ========================================================

    async fn do_dispatch(
        &mut self,
        client_id: ClientId,
        request_id: Option<RequestId>,
        cmd: VoiceControlCommand,
    ) {
        let result = match cmd {
            VoiceControlCommand::RegisterSource {
                local_ref,
                kind,
                label,
            } => {
                self.do_register_source(client_id, local_ref, kind, label)
                    .await
            }
            VoiceControlCommand::UnregisterSource { local_ref } => {
                self.do_unregister_source(client_id, local_ref)
            }
            VoiceControlCommand::Subscribe { source } => self.do_subscribe(client_id, source).await,
            VoiceControlCommand::Unsubscribe { source } => self.do_unsubscribe(client_id, source),
        };

        if let Err(e) = result {
            warn!(%client_id, ?e, "voice control command failed");
            self.broadcast(VoiceControlEvent::Error {
                request_id,
                code: e.code(),
                message: e.to_string(),
            });
        }
    }

    // ========================================================
    // sources
    // ========================================================

    async fn do_register_source(
        &mut self,
        client_id: ClientId,
        local_ref: u64,
        kind: SourceKind,
        label: String,
    ) -> Result<()> {
        let client = self.clients.get(&client_id).ok_or(Error::ClientNotFound)?;

        if client.owned.len() >= self.config.max_sources_per_client {
            return Err(Error::TooManySources);
        }
        if client.owned.contains_key(&local_ref) {
            return Err(Error::DuplicateLocalRef { local_ref });
        }

        let next = self.next_ssrc.entry(kind).or_insert(kind.base().max(1));
        let ssrc = Ssrc(*next);
        if !kind.range().contains(&ssrc.0) {
            return Err(Error::SsrcRangeExhausted { kind });
        }
        *next += 1;
        let identity = Identity(ssrc, Slot(0));

        // Создаём паблишер в VoiceBus
        let publisher = self.voice_bus.add_publisher_async(identity).await?;

        // Перемещаем publisher в IncomingVoice (не клонируем!)
        let Some(client) = self.clients.get_mut(&client_id) else {
            self.voice_bus.remove_publisher(identity).ok();
            return Err(Error::ClientNotFound);
        };
        if client
            .owned_cmd_tx
            .send(OwnedCommand::Add {
                identity,
                publisher,
            })
            .is_err()
        {
            self.voice_bus.remove_publisher(identity).ok();
            return Err(Error::IncomingClosed);
        }
        client.owned.insert(local_ref, identity);

        // В SourceCtx паблишер НЕ храним — он уже в IncomingVoice
        self.sources.insert(
            identity,
            SourceCtx {
                owner: client_id,
                kind,
                label: label.clone(),
            },
        );

        debug!(%client_id, %identity, %kind, local_ref, "source registered");
        self.broadcast(VoiceControlEvent::SourceAdded {
            owner: client_id,
            local_ref,
            identity,
            kind,
            label,
        });
        Ok(())
    }

    fn do_unregister_source(&mut self, client_id: ClientId, local_ref: u64) -> Result<()> {
        let client = self
            .clients
            .get_mut(&client_id)
            .ok_or(Error::ClientNotFound)?;
        let Some(identity) = client.owned.remove(&local_ref) else {
            return Ok(());
        };

        // Сначала убираем из IncomingVoice, потом закрываем паблишер
        client
            .owned_cmd_tx
            .send(OwnedCommand::Remove { identity })
            .ok();

        if self.sources.remove(&identity).is_some() {
            self.voice_bus.remove_publisher(identity).ok();
            self.broadcast(VoiceControlEvent::SourceRemoved { identity });
        }
        Ok(())
    }

    // ========================================================
    // subscriptions
    // ========================================================

    async fn do_subscribe(&mut self, client_id: ClientId, source: Identity) -> Result<()> {
        let src = self.sources.get(&source).ok_or(Error::SourceNotFound)?;
        if src.owner == client_id {
            return Err(Error::CannotSubscribeToSelf);
        }
        let client = self.clients.get(&client_id).ok_or(Error::ClientNotFound)?;
        if client.outgoing.contains_key(&source) {
            return Ok(());
        }

        let session = client.session.clone();
        let sink = Identity(INTERNAL_SSRC, self.next_sink_slot()?);

        // НОВАЯ подписка на этого подписчика — отдельный BusReceiver
        let mut rx = self
            .voice_bus
            .add_subscriber_async(source, sink)
            .await?
            .into_async();

        // Отдельный DatagramSender на подписку
        let mut sender = Datagram::sender_only(session);
        let task = tokio::spawn(async move {
            while let Ok(dgram) = rx.recv().await {
                let identity = dgram.identity;
                if sender.forward(dgram, identity).await.is_err() {
                    break;
                }
            }
        });

        let Some(client) = self.clients.get_mut(&client_id) else {
            task.abort();
            self.voice_bus.remove_subscriber(source, sink).ok();
            return Err(Error::ClientNotFound);
        };
        client.outgoing.insert(source, OutgoingCtx { sink, task });

        self.broadcast(VoiceControlEvent::Subscribed {
            subscriber: client_id,
            source,
        });
        Ok(())
    }

    fn do_unsubscribe(&mut self, client_id: ClientId, source: Identity) -> Result<()> {
        let client = self
            .clients
            .get_mut(&client_id)
            .ok_or(Error::ClientNotFound)?;
        let Some(out) = client.outgoing.remove(&source) else {
            return Ok(());
        };

        out.task.abort();
        self.voice_bus.remove_subscriber(source, out.sink).ok();
        self.broadcast(VoiceControlEvent::Unsubscribed {
            subscriber: client_id,
            source,
        });
        Ok(())
    }
}

impl Handler for RoomCoordinator {
    type Message = RoomCommand;
    type Error = Error;

    async fn handle(&mut self, msg: RoomCommand) -> Result<bool> {
        match msg {
            RoomCommand::Shutdown => {
                for (id, _) in self.sources.drain() {
                    self.voice_bus.remove_publisher(id).ok();
                }
                for (_, c) in self.clients.drain() {
                    for (_, out) in c.outgoing {
                        out.task.abort();
                    }
                    self.event_bus
                        .remove_subscriber(ROOM_EVENTS_ID, c.event_sink)
                        .ok();
                }
                self.event_bus.remove_publisher(ROOM_EVENTS_ID).ok();
                info!("room coordinator shutdown");
                return Ok(true);
            }
            RoomCommand::RegisterClient {
                client_id,
                display_name,
                session,
                owned_cmd_tx,
                reply,
            } => {
                let result = self
                    .do_register_client(client_id, display_name, session, owned_cmd_tx)
                    .await;
                reply.send(result);
                Ok(false)
            }
            RoomCommand::Dispatch {
                client_id,
                request_id,
                command,
            } => {
                self.do_dispatch(client_id, request_id, command).await;
                Ok(false)
            }
            RoomCommand::UnregisterClient { client_id } => {
                self.do_unregister_client(client_id);
                Ok(false)
            }
        }
    }

    async fn receive(&mut self) -> Result<Option<RoomCommand>> {
        Ok(self.command_rx.recv().await.ok())
    }

    fn display_name() -> &'static str {
        "RoomCoordinator"
    }
}
