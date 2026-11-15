use std::marker::PhantomData;

use lib_protocol::handler::Handler;
use lib_protocol::identifiers::StreamId;
use lib_quic::stream::Kind;
use tracing::{info, warn};

use crate::channel::stream_channel;
use crate::connection::{Connection, Slot};
use crate::role::{ServiceRole, StreamContext};
use crate::stream::ControlHandler;

impl<S: ServiceRole> Connection<S> {
    pub(crate) fn spawn_control(&mut self) {
        let Some(parts) = self.control_parts.take() else {
            warn!(conn = %self.id, "control already spawned");
            return;
        };
        let stream_id = parts.stream_id;
        let kind = crate::stream::CONTROL_KIND;
        let (tx, rx) = stream_channel::<S>(64);

        let handler = ControlHandler::<S>::new(
            self.id,
            stream_id,
            self.orchestrator.clone(),
            rx,
            parts.reader,
            parts.writer,
            self.state_reader(),
        );
        self.slots.insert(stream_id, Slot { kind, tx });
        let _ = self.group.set_master(stream_id, kind);
        self.tasks.spawn(async move {
            handler.run_loop().await;
            (stream_id, kind)
        });
        self.orchestrator.stream_opened(self.id, stream_id, kind);
        info!(conn = %self.id, %stream_id, "control spawned");
    }

    pub(crate) async fn open_streams(&mut self) {
        let opened = self.opened_streams.take();
        for (kind, stream_id) in opened {
            self.open_one(kind, stream_id).await;
        }
    }

    pub(crate) async fn open_one(&mut self, kind: Kind, stream_id: StreamId) {
        let (send, recv) = match S::open_bi_stream(&self.session, kind, stream_id).await {
            Ok(v) => v,
            Err(e) => {
                warn!(conn = %self.id, %stream_id, "open_bi: {e:?}");
                return;
            }
        };
        let (tx, rx) = stream_channel::<S>(64);
        self.slots.insert(stream_id, Slot { kind, tx });
        self.group.add_child(stream_id, kind);
        self.orchestrator.stream_opened(self.id, stream_id, kind);

        let ctx = StreamContext::<S> {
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
