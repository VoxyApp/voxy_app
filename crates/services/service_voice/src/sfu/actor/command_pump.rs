//! `CommandPump` — читает `VoiceControlCommand` из QUIC stream
//! и передаёт координатору.

use lib_protocol::Message;
use lib_protocol::handler::Handler;
use lib_quic::stream::VoiceControlReader;
use lib_services::voice_control::{ClientId, VoiceControlCommand};

use crate::sfu::room::RoomSender;
use crate::{Error, Result};

pub struct CommandPump {
    reader: VoiceControlReader,
    room: RoomSender,
    client_id: ClientId,
}

impl CommandPump {
    pub fn new(reader: VoiceControlReader, room: RoomSender, client_id: ClientId) -> Self {
        Self {
            reader,
            room,
            client_id,
        }
    }
}

impl Handler for CommandPump {
    type Message = Message<VoiceControlCommand>;
    type Error = Error;

    async fn handle(&mut self, msg: Message<VoiceControlCommand>) -> Result<bool> {
        let request_id = Some(msg.envelope.request_id);
        self.room
            .dispatch(self.client_id, request_id, msg.envelope.payload)
            .await;
        Ok(false)
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        Ok(self.reader.receive_message().await?)
    }

    fn display_name() -> &'static str {
        "VoiceControlCmdPump"
    }
}
