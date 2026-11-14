//! Server-initiated stream opening.
//!
//! `Connection::on_open` calls `open_streams`, which iterates the
//! `opened_streams` list from `ConnectionState` and opens each one on the wire.

use lib_protocol::handler::Handler;
use lib_quic::stream::QuicStream;
use lib_services::stream_kinds::VoiceControlStreamExt;
use lib_services::stream_type::StreamType;
use tracing::warn;

use crate::app::channel::stream_channel;
use crate::app::connection::{Connection, Slot};
use crate::app::streams::VoiceControlHandler;

impl Connection {
    pub(crate) async fn open_streams(&mut self) {
        // Snapshot opened_streams — `state.get()` returns a `Ref`, drop it
        // before touching `self` mutably.
        let opened: Vec<lib_services::gateway::OpenedStream> =
            self.state.get().opened_streams.clone();

        for o in opened {
            match o.ty {
                StreamType::VoiceControl => {
                    match QuicStream::open_voice_control(&self.session, o.stream_id, true).await {
                        Ok((reader, writer)) => {
                            let (event_tx, event_rx) = stream_channel(64);
                            let handler = VoiceControlHandler::new(
                                self.id,
                                o.stream_id,
                                self.service.clone(),
                                event_rx,
                                reader,
                                writer,
                                self.state_reader(),
                            );
                            self.tasks.spawn(async move {
                                handler.run_loop().await;
                                (o.stream_id, o.ty)
                            });
                            self.slots.insert(
                                o.stream_id,
                                Slot {
                                    ty: o.ty,
                                    tx: event_tx,
                                },
                            );
                            self.service.stream_opened(self.id, o.stream_id, o.ty);
                        }
                        Err(e) => {
                            warn!(
                                conn = %self.id,
                                stream_id = %o.stream_id,
                                "open voice_control failed: {e}",
                            );
                        }
                    }
                }
                other => {
                    warn!(conn = %self.id, ?other, "unsupported stream in opened_streams");
                }
            }
        }
    }
}
