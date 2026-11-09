//! `RoomHandle` и `RoomSender`.

use crate::sfu::channel::{
    OwnedCmdTx, RegisterReply, RegisteredClient, RoomCmdTx, RoomCmdTxAsync, RoomCommand,
};
use crate::sfu::room::coordinator::{ROOM_EVENTS_ID, RoomConfig, RoomCoordinator};
use crate::{Error, Result};
use crossfire::{mpsc, oneshot::oneshot};
use lib_protocol::handler::Handler;
use lib_protocol::identifiers::RequestId;
use lib_quic::Session;
use lib_quic::bus::VoiceBusSender;
use lib_services::voice_control::{ClientId, EventBusSender, VoiceControlCommand};
use tokio::task::JoinHandle;

// ============================================================
// RoomSender
// ============================================================

#[derive(Clone)]
pub struct RoomSender {
    tx: RoomCmdTxAsync,
}

impl RoomSender {
    pub async fn register_client(
        &self,
        client_id: ClientId,
        display_name: String,
        session: Session,
        owned_cmd_tx: OwnedCmdTx,
    ) -> Result<RegisteredClient> {
        let (reply_tx, reply_rx): (RegisterReply, _) = oneshot::<Result<RegisteredClient>>();
        self.tx
            .send(RoomCommand::RegisterClient {
                client_id,
                display_name,
                session,
                owned_cmd_tx,
                reply: reply_tx,
            })
            .await
            .map_err(|_| Error::RoomClosed)?;
        reply_rx.recv_async().await.map_err(|_| Error::RoomClosed)?
    }

    pub async fn dispatch(
        &self,
        client_id: ClientId,
        request_id: Option<RequestId>,
        command: VoiceControlCommand,
    ) {
        let _ = self
            .tx
            .send(RoomCommand::Dispatch {
                client_id,
                request_id,
                command,
            })
            .await;
    }

    pub async fn unregister_client(&self, client_id: ClientId) {
        let _ = self
            .tx
            .send(RoomCommand::UnregisterClient { client_id })
            .await;
    }
}

// ============================================================
// RoomHandle
// ============================================================

pub struct RoomHandle {
    sender: RoomSender,
    join: Option<JoinHandle<()>>,
}

impl RoomHandle {
    pub fn spawn(
        voice_bus: VoiceBusSender,
        event_bus: EventBusSender,
        config: RoomConfig,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::bounded_async::<RoomCommand>(256);

        let event_publisher = event_bus.add_publisher(ROOM_EVENTS_ID)?;

        let coordinator = RoomCoordinator::new(rx, voice_bus, event_bus, event_publisher, config);
        let join = tokio::spawn(coordinator.run_loop());

        Ok(Self {
            sender: RoomSender { tx },
            join: Some(join),
        })
    }

    pub fn sender(&self) -> RoomSender {
        self.sender.clone()
    }
}

impl Drop for RoomHandle {
    fn drop(&mut self) {
        let _ = self.sender.tx.try_send(RoomCommand::Shutdown);
        if let Some(j) = self.join.take() {
            j.abort();
        }
    }
}
