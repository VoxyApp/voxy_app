use lib_protocol::ResumeHash;
use lib_protocol::identifiers::{ConnectionId, StreamId};
use lib_protocol::state::StateReader;
use std::time::Duration;
use tokio::sync::oneshot;

use lib_services::stream_type::StreamType;

use crate::Error;
use crate::app::channel::{ConnCmdTxAsync, ServiceCmdTxAsync};
use crate::app::command::{RegisterOutcome, ServiceCommand};
use crate::app::event::InboundMessage;
use crate::app::ids::StreamBudget;
use crate::app::state::ConnectionState;

/// Typed wrapper over the Service command channel.
#[derive(Clone)]
pub struct ServiceClient {
    tx: ServiceCmdTxAsync,
}

impl ServiceClient {
    pub fn new(tx: ServiceCmdTxAsync) -> Self {
        Self { tx }
    }

    pub fn raw(&self) -> ServiceCmdTxAsync {
        self.tx.clone()
    }

    pub async fn register(
        &self,
        state: StateReader<ConnectionState>,
        budget: StreamBudget,
        resume_hash: Option<ResumeHash>,
        conn_tx: ConnCmdTxAsync,
    ) -> Result<RegisterOutcome, Error> {
        let (resp_tx, resp_rx) = oneshot::channel();
        self.tx
            .send(ServiceCommand::Register {
                state,
                budget,
                resume_hash,
                conn_tx,
                resp: resp_tx,
            })
            .await
            .map_err(|_| Error::Internal("service channel closed".into()))?;

        match tokio::time::timeout(Duration::from_secs(5), resp_rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(Error::Internal("service dropped register response".into())),
            Err(_) => Err(Error::Internal("service register timeout".into())),
        }
    }

    pub fn stream_opened(&self, conn: ConnectionId, stream_id: StreamId, ty: StreamType) {
        let _ = self.tx.try_send(ServiceCommand::StreamOpened {
            conn,
            stream_id,
            ty,
        });
    }

    pub fn stream_closed(&self, conn: ConnectionId, stream_id: StreamId) {
        let _ = self
            .tx
            .try_send(ServiceCommand::StreamClosed { conn, stream_id });
    }

    pub async fn inbound(&self, conn: ConnectionId, msg: InboundMessage) -> Result<(), Error> {
        self.tx
            .send(ServiceCommand::Inbound { conn, msg })
            .await
            .map_err(|_| Error::Internal("service channel closed".into()))
    }
}
