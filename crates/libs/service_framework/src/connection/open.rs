use lib_protocol::handler::Handler;
use lib_protocol::identifiers::StreamId;
use lib_transport::StreamTransport;
use lib_transport::quic::transport::QuicTransport;
use lib_transport::stream::{Kind, Stream};
use tracing::{info, warn};

use crate::channel::stream_channel;
use crate::connection::Connection;
use crate::role::{ServiceRole, StreamContext};
use crate::stream::ControlHandler;

impl<S: ServiceRole> Connection<S> {
    /// Spawn `ControlHandler` as the master stream. Must run before
    /// `open_streams`: children register under the master in `StreamGroup`,
    /// and `ChildClosed` notifications are routed through the master slot.
    pub(crate) fn spawn_control(&mut self) {
        let Some(parts) = self.control_parts.take() else {
            warn!(conn = %self.id, "control already spawned");
            return;
        };
        let stream_id = parts.stream_id;
        let kind = crate::stream::CONTROL_KIND;
        let (tx, rx) = stream_channel::<S>();

        let handler = ControlHandler::<QuicTransport, S>::new(
            self.id,
            stream_id,
            self.orchestrator.clone(),
            rx,
            parts.reader,
            parts.writer,
            self.state_reader(),
        );
        self.slots.insert(stream_id, kind, tx);
        let _ = self.group.set_master(stream_id, kind);
        self.tasks.spawn(async move {
            handler.run_loop().await;
            (stream_id, kind)
        });
        self.orchestrator.stream_opened(self.id, stream_id, kind);
        info!(conn = %self.id, %stream_id, "control spawned");
    }

    /// Open every stream announced in `HandshakeOutcome::opened_streams`.
    /// Each call is budget-checked by `open_one`.
    pub(crate) async fn open_streams(&mut self) {
        let opened = self.opened_streams.take();
        for (kind, stream_id) in opened {
            self.open_one(kind, stream_id).await;
        }
    }

    /// Open one server-initiated stream of `kind`.
    ///
    /// Refuses if `slots.count_by_kind(kind) >= budget.limit_for(kind)` —
    /// this is what makes `StreamBudget` more than bookkeeping. Handshake
    /// and orchestrator `Action::OpenStream` both go through here.
    ///
    /// `limit == 0` (kind explicitly forbidden) is `error!` — almost
    /// certainly a misconfiguration, worth surfacing loudly.
    pub(crate) async fn open_one(&mut self, kind: Kind, stream_id: StreamId) {
        let limit = self.budget.limit_for(kind);
        let current = self.slots.count_by_kind(kind);
        if current >= limit {
            if limit == 0 {
                tracing::error!(
                    conn = %self.id,
                    %stream_id,
                    %kind,
                    "open_one: kind is forbidden by budget (limit=0)",
                );
            } else {
                warn!(
                    conn = %self.id,
                    %stream_id,
                    %kind,
                    limit,
                    current,
                    "open_one: budget exhausted, refusing",
                );
            }
            return;
        }

        let (send, recv) = match self.transport.open_bi_raw(kind, stream_id).await {
            Ok(v) => v,
            Err(e) => {
                warn!(conn = %self.id, %stream_id, "open_bi: {e:?}");
                return;
            }
        };

        let (tx, rx) = stream_channel::<S>();
        self.slots.insert(stream_id, kind, tx);
        self.group.add_child(stream_id, kind);
        self.orchestrator.stream_opened(self.id, stream_id, kind);

        let ctx = StreamContext::<QuicTransport, S> {
            conn: self.id,
            stream_id,
            kind,
            state: self.state_reader(),
            orchestrator: self.orchestrator.clone(),
            events: rx,
            send,
            recv,
        };
        let fut = S::build_handler(ctx);
        self.tasks.spawn(async move {
            fut.await;
            (stream_id, kind)
        });
    }
}
