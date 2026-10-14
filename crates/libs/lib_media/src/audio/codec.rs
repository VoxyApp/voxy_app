pub const OPUS_SAMPLE_RATE: usize = 48000;
pub const OPUS_FRAME_SIZE: usize = 960; // 20ms @ 48kHz & 1 ch"
pub const OPUS_FRAME_DURATION_MS: usize = 20;
pub const OPUS_MAX_PACKET_SIZE: usize = 1275;
pub const OPUS_BITRATE_VOIP: usize = 24000;
pub const OPUS_BITRATE_MUSIC: usize = 96000;
pub const OPUS_PAYLOAD_TYPE: u8 = 111;

/// 1ch of opus frame
pub const OPUS_CAPTURE_FRAME_SIZE: usize = OPUS_SAMPLE_RATE * OPUS_FRAME_DURATION_MS / 1000;
