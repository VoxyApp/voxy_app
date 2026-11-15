//! Stream budget per connection.

use lib_services::gateway::WantedStream;
use lib_services::stream::StreamType;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted_n(ty: StreamType, n: usize) -> Vec<WantedStream> {
        (0..n).map(|_| WantedStream::new(ty)).collect()
    }

    #[test]
    fn default_constants() {
        assert_eq!(StreamBudget::DEFAULT.control, 1);
        assert_eq!(StreamBudget::DEFAULT.voice_control, 2);
        assert_eq!(StreamBudget::DEFAULT.media, 0);
    }

    #[test]
    fn empty_wanted_yields_zero_voice_control() {
        let b = StreamBudget::from_wanted(&[]);
        assert_eq!(b.control, 1);
        assert_eq!(b.voice_control, 0);
        assert_eq!(b.media, 0);
    }

    #[test]
    fn one_wanted_yields_one_voice_control() {
        let b = StreamBudget::from_wanted(&wanted_n(StreamType::VoiceControl, 1));
        assert_eq!(b.voice_control, 1);
    }

    #[test]
    fn clamps_at_default_cap() {
        // DEFAULT.voice_control == 2
        let b = StreamBudget::from_wanted(&wanted_n(StreamType::VoiceControl, 5));
        assert_eq!(b.voice_control, 2);
    }

    #[test]
    fn other_wanted_types_do_not_count() {
        let mut wanted = wanted_n(StreamType::Chat, 3);
        wanted.push(WantedStream::new(StreamType::File));
        let b = StreamBudget::from_wanted(&wanted);
        assert_eq!(b.voice_control, 0);
    }

    #[test]
    fn mixed_wanted_counts_only_voice_control() {
        let mut wanted = wanted_n(StreamType::Chat, 2);
        wanted.extend(wanted_n(StreamType::VoiceControl, 1));
        wanted.push(WantedStream::new(StreamType::File));
        let b = StreamBudget::from_wanted(&wanted);
        assert_eq!(b.voice_control, 1);
    }

    #[test]
    fn limit_for_each_type() {
        let b = StreamBudget::DEFAULT;
        assert_eq!(b.limit_for(StreamType::Control), 1);
        assert_eq!(b.limit_for(StreamType::VoiceControl), 2);
        assert_eq!(b.limit_for(StreamType::Chat), 0);
        assert_eq!(b.limit_for(StreamType::File), 0);
        assert_eq!(b.limit_for(StreamType::Notification), 0);
        assert_eq!(b.limit_for(StreamType::Presence), 0);
    }
}
