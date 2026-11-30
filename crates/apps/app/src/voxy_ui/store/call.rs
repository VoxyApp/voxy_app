//! Call / voice-channel state: active call, voice participants, servers.

pub use crate::voxy_ui::data::types::{ActiveCallState, VoiceParticipant};

/// Call sub-store — owns `call`, `joined_voice_channel_id`, `voice_channels`,
/// `selected_voice_channel`, `voice_participants`, and the server list.
#[derive(Clone, Debug, Default)]
pub struct CallStore {
    pub call: ActiveCallState,
    pub joined_voice_channel_id: Option<u64>,
    pub voice_channels: Vec<String>,
    pub selected_voice_channel: String,
    pub voice_participants: Vec<VoiceParticipant>,
}
