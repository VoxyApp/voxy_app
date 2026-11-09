//! `EventPump` — единственный владелец `VoiceControlWriter`.
//!
//! Сначала отправляет `Snapshot` (полученный при регистрации),
//! затем — поток событий из `EventBus`.

use lib_protocol::Envelope;
use lib_protocol::handler::Handler;
use lib_quic::stream::VoiceControlWriter;
use lib_services::voice_control::{EventStreamAsync, RoomSnapshot, VoiceControlEvent};

use crate::{Error, Result};

pub struct EventPump {
    writer: VoiceControlWriter,
    snapshot: Option<RoomSnapshot>,
    event_stream: EventStreamAsync,
}

impl EventPump {
    pub fn new(
        writer: VoiceControlWriter,
        snapshot: RoomSnapshot,
        event_stream: EventStreamAsync,
    ) -> Self {
        Self {
            writer,
            snapshot: Some(snapshot),
            event_stream,
        }
    }
}

impl Handler for EventPump {
    type Message = Envelope<VoiceControlEvent>;
    type Error = Error;

    async fn handle(&mut self, env: Envelope<VoiceControlEvent>) -> Result<bool> {
        self.writer.send_message(&env).await?;
        Ok(false)
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        if let Some(snap) = self.snapshot.take() {
            return Ok(Some(Envelope::new(VoiceControlEvent::Snapshot {
                snapshot: snap,
            })));
        }
        match self.event_stream.recv().await {
            Ok(evt) => Ok(Some(Envelope::new(evt))),
            Err(_) => Ok(None), // remove_subscriber на нашей sink
        }
    }

    fn display_name() -> &'static str {
        "VoiceControlEvtPump"
    }
}
