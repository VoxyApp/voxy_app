//! Server-initiated stream opening.
//!
//! `Connection::on_open` first spawns `ControlHandler` (the master stream),
//! then iterates `Connection::opened_streams` to open every child
//! (`VoiceControl`) and spawn its handler.

use lib_models::stream::StreamType;
use lib_models::stream::kinds::VoiceControlStreamExt;
use lib_protocol::handler::Handler;
use lib_quic::stream::QuicStream;
use tracing::{info, warn};

use crate::app::channel::stream_channel;
use crate::app::connection::{Connection, Slot};
use crate::app::streams::{ControlHandler, VoiceControlHandler};

impl Connection {
    /// Spawn `ControlHandler` as the master stream.
    ///
    /// Must be called before `open_streams` — children register under the
    /// master in `StreamGroup`, and `ChildClosed` notifications are routed
    /// through the master's slot.
    pub(crate) fn spawn_control(&mut self) {
        let Some(parts) = self.control_parts.take() else {
            warn!(conn = %self.id, "control parts already consumed");
            return;
        };

        let stream_id = parts.stream_id;
        let (event_tx, event_rx) = stream_channel(64);

        let handler = ControlHandler::new(
            self.id,
            stream_id,
            self.service.clone(),
            event_rx,
            parts.reader,
            parts.writer,
            self.state_reader(),
        );

        self.slots.insert(
            stream_id,
            Slot {
                ty: StreamType::Control,
                tx: event_tx,
            },
        );

        if let Err(e) = self.group.set_master(stream_id, StreamType::Control.kind()) {
            warn!(conn = %self.id, "set_master failed: {e}");
        }

        self.tasks.spawn(async move {
            handler.run_loop().await;
            (stream_id, StreamType::Control)
        });

        self.service
            .stream_opened(self.id, stream_id, StreamType::Control);

        info!(conn = %self.id, stream_id = %stream_id, "control spawned as master");
    }

    /// Open all streams announced in `ServerHello.opened_streams`.
    ///
    /// `opened_streams` lives on `Connection` (moved in from the handshake),
    /// not in shared state — `std::mem::take` moves it out with zero copies.
    pub(crate) async fn open_streams(&mut self) {
        let opened = std::mem::take(&mut self.opened_streams);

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
                            self.group.add_child(o.stream_id, o.ty.kind());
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
