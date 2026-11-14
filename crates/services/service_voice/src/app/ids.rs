//! Stream budget per connection.

use lib_services::gateway::WantedStream;
use lib_services::stream_type::StreamType;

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

    /// Per-type caps are server policy; client's `wanted_streams` only
    /// determines *whether* a type is allowed at all and how many are opened.
    pub fn from_wanted(wanted: &[WantedStream]) -> Self {
        let voice_control = wanted
            .iter()
            .filter(|w| w.ty == StreamType::VoiceControl)
            .count()
            .min(Self::DEFAULT.voice_control as usize) as u8;

        Self {
            control: 1,
            voice_control,
            media: 0,
        }
    }

    pub fn limit_for(&self, ty: StreamType) -> u8 {
        match ty {
            StreamType::Control => self.control,
            StreamType::VoiceControl => self.voice_control,
            _ => 0,
        }
    }
}
