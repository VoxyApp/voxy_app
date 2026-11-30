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

impl CallStore {
    pub fn start_call_internal(
        &mut self,
        chat_id: u64,
        title: String,
        is_server_call: bool,
        overlay_over_chat: bool,
        participants: Vec<String>,
        now_secs: f64,
    ) {
        let initials: String = title
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        self.call.active = true;
        self.call.is_server_call = is_server_call;
        self.call.overlay_over_chat = overlay_over_chat;
        self.call.chat_id = chat_id;
        self.call.peer_name = title;
        self.call.peer_initials = if initials.is_empty() {
            "U".into()
        } else {
            initials
        };
        self.call.participants = participants;
        self.call.started_at = now_secs;
        self.call.mic_muted = false;
    }

    pub fn start_call(&mut self, chat_id: u64, title: String, now_secs: f64) {
        let parts = vec![title.clone(), "Вы".into()];
        self.start_call_internal(chat_id, title, false, true, parts, now_secs);
    }

    pub fn current_speaker_name(&self, now_secs: f64) -> Option<String> {
        if !self.call.active || self.call.participants.is_empty() {
            return None;
        }
        let idx = ((now_secs / 2.6) as usize) % self.call.participants.len();
        self.call.participants.get(idx).cloned()
    }
}
