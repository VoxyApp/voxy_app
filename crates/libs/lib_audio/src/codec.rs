pub const OPUS_SAMPLE_RATE: u32 = 48000;
pub const OPUS_CHANNELS: u16 = 1;
pub const OPUS_FRAME_SIZE: usize = 960; // 20ms @ 48kHz
pub const OPUS_FRAME_DURATION_MS: u32 = 20;
pub const OPUS_MAX_PACKET_SIZE: usize = 1275;
pub const OPUS_BITRATE_VOIP: u32 = 24000;
pub const OPUS_BITRATE_MUSIC: u32 = 96000;
pub const OPUS_PAYLOAD_TYPE: u8 = 111;
