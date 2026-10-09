mod factory;
mod reader;
mod writer;

pub use factory::QuicStream;
pub use reader::{QuicStreamReader, ReadState};
pub use writer::QuicStreamWriter;

use super::{Error, Result};
pub use lib_protocol::{
    CHAT_MESSAGE_SIZE, CONTROL_MESSAGE_SIZE, FILE_MESSAGE_SIZE, NOTIFICATION_MESSAGE_SIZE,
    PRESENCE_MESSAGE_SIZE, VOICE_CONTROL_MESSAGE_SIZE,
};

const HEADER_SIZE: usize = 4;

// Aliases для ридеров и райтеров
pub type ControlReader = QuicStreamReader<CONTROL_MESSAGE_SIZE>;
pub type ControlWriter = QuicStreamWriter;
pub type ChatReader = QuicStreamReader<CHAT_MESSAGE_SIZE>;
pub type ChatWriter = QuicStreamWriter;
pub type FileReader = QuicStreamReader<FILE_MESSAGE_SIZE>;
pub type FileWriter = QuicStreamWriter;
pub type NotificationReader = QuicStreamReader<NOTIFICATION_MESSAGE_SIZE>;
pub type NotificationWriter = QuicStreamWriter;
pub type PresenceReader = QuicStreamReader<PRESENCE_MESSAGE_SIZE>;
pub type PresenceWriter = QuicStreamWriter;
pub type VoiceControlReader = QuicStreamReader<VOICE_CONTROL_MESSAGE_SIZE>;
pub type VoiceControlWriter = QuicStreamWriter;

// Пары (Reader, Writer)
pub type ControlStreamsPair = (ControlReader, ControlWriter);
pub type ChatStreamsPair = (ChatReader, ChatWriter);
pub type FileStreamsPair = (FileReader, FileWriter);
pub type NotificationStreamsPair = (NotificationReader, NotificationWriter);
pub type PresenceStreamsPair = (PresenceReader, PresenceWriter);
pub type VoiceControlStreamsPair = (VoiceControlReader, VoiceControlWriter);

#[cfg(test)]
mod tests;
