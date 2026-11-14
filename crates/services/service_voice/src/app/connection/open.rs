use lib_protocol::StreamType;
use lib_protocol::handler::Handler;
use lib_quic::RecvStream;
use lib_quic::SendStream;
use lib_quic::stream::QuicStream;

use crate::Error;
use crate::Result;
use crate::app::channel::stream_channel;
use crate::app::connection::{Connection, Slot};
use crate::app::streams::VoiceControlHandler;

impl Connection {
    pub(crate) fn open_stream(
        &mut self,
        ty: StreamType,
        mut send: SendStream,
        recv: RecvStream,
    ) -> Result<()> {
        if matches!(ty, StreamType::Control) {
            let _ = send.reset(1u32.into());
            return Err(Error::Internal("control stream already registered".into()));
        }

        let limit = self.budget.limit_for(ty);
        if limit == 0 || self.count(ty) >= limit {
            let _ = send.reset(1u32.into());
            return Err(Error::Internal(format!("stream limit exceeded for {ty:?}")));
        }

        let key = self.alloc_key();
        let (event_tx, event_rx) = stream_channel(64);

        match ty {
            StreamType::VoiceControl => {
                let (reader, writer) = QuicStream::voice_control_from_parts(send, recv, true)?;
                let handler = VoiceControlHandler::new(
                    self.id,
                    key,
                    self.service.clone(),
                    event_rx,
                    reader,
                    writer,
                    self.state_reader(),
                );
                self.tasks.spawn(async move {
                    handler.run_loop().await;
                    (key, ty)
                });
            }
            other => {
                let _ = send.reset(2u32.into());
                return Err(Error::Internal(format!("unsupported stream: {other:?}")));
            }
        }

        self.slots.insert(key, Slot { ty, tx: event_tx });
        self.service.stream_opened(self.id, key, ty);
        Ok(())
    }
}
