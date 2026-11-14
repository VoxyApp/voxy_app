//! Stream-level identifiers, local to a connection.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamKey(pub u64);

/// Stream budget per connection. Derived from `ClientHello::wanted_streams`.
#[derive(Debug, Clone, Copy)]
pub struct StreamBudget {
    pub control: u8,
    pub voice_control: u8,
    pub media: u8,
}

impl StreamBudget {
    pub const DEFAULT: Self = Self {
        control: 1,
        voice_control: 2,
        media: 0,
    };

    pub fn limit_for(&self, ty: lib_protocol::StreamType) -> u8 {
        match ty {
            lib_protocol::StreamType::Control => self.control,
            lib_protocol::StreamType::VoiceControl => self.voice_control,
            _ => 0,
        }
    }
}
