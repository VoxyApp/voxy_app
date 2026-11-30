//! Call / voice-channel state: active call, voice participants, servers.

use super::chat::ChatPreview;
use super::server::ServerItem;

#[derive(Clone, Debug)]
pub struct VoiceParticipant {
    pub name: String,
    pub volume: f32,
}

#[derive(Clone, Debug)]
pub struct ActiveCallState {
    pub active: bool,
    pub is_server_call: bool,
    pub overlay_over_chat: bool,
    pub close_voice_tab_requested: bool,
    pub chat_id: u64,
    pub peer_name: String,
    pub peer_initials: String,
    pub participants: Vec<String>,
    pub started_at: f64,
    pub mic_muted: bool,
    pub cam_enabled: bool,
    pub cam_setup_open: bool,
    pub cam_device_idx: usize,
    pub cam_resolution_idx: usize,
    pub cam_mirror: bool,
    pub cam_blur_bg: bool,
}

impl Default for ActiveCallState {
    fn default() -> Self {
        Self {
            active: false,
            is_server_call: false,
            overlay_over_chat: false,
            close_voice_tab_requested: false,
            chat_id: 1,
            peer_name: "Аня Соколова".into(),
            peer_initials: "АС".into(),
            participants: vec![
                "Аня Соколова".into(),
                "Кирилл Петров".into(),
                "Дмитрий Волков".into(),
                "Вадим Морозов".into(),
            ],
            started_at: 0.0,
            mic_muted: false,
            cam_enabled: false,
            cam_setup_open: false,
            cam_device_idx: 0,
            cam_resolution_idx: 0,
            cam_mirror: true,
            cam_blur_bg: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CallStore {
    pub call: ActiveCallState,
    pub joined_voice_channel_id: Option<u64>,
    pub voice_channels: Vec<String>,
    pub selected_voice_channel: String,
    pub voice_participants: Vec<VoiceParticipant>,
    pub servers: Vec<ServerItem>,
    pub selected_server_id: Option<u64>,
    pub server_list_collapsed: bool,
    pub selected_server_channel_id: Option<u64>,
}
