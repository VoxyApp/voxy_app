#[derive(Debug, Clone)]
pub struct SlotState {
    pub seq: u32,
    pub rtp_timestamp: u32,
    clock_rate: u32,
    packet_interval_ms: u32,
    pub enabled: bool,
}

impl SlotState {
    pub fn new(clock_rate: u32, packet_interval_ms: u32) -> Self {
        Self {
            seq: rand::random::<u32>(),
            rtp_timestamp: rand::random::<u32>(),
            clock_rate,
            packet_interval_ms,
            enabled: true,
        }
    }

    pub const fn next_sequence(&mut self) -> u32 {
        let seq = self.seq;
        self.seq = self.seq.wrapping_add(1);
        seq
    }

    pub const fn next_timestamp(&mut self) -> u32 {
        let samples_per_packet = (self.clock_rate * self.packet_interval_ms) / 1000;
        let ts = self.rtp_timestamp;
        self.rtp_timestamp = self.rtp_timestamp.wrapping_add(samples_per_packet);
        ts
    }
}
