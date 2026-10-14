use crate::bus::kind::AudioPublisher;
use crate::bus::{
    AudioComponent, AudioPublisherTrait, BaseAudioPublisher, Error, FRAME_SIZE, Result,
};
use crate::processing::jitter::NetworkStats;
use crate::{
    JitterBuffer,
    bus::{AudioFormat, AudioFrame},
    decoder::{AudioDecoder, opus::OpusDecoder},
};
use lib_protocol::Identity;
use lib_protocol::bytes::BytesMut;
use lib_quic::datagram::{Datagram, DatagramType};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::info;
use vibraudio::core::Channels;

const TARGET_UPDATE_INTERVAL_MS: u64 = 3000;
const MIN_CHANGE_MS: f64 = 5.0;
const MAX_TARGET_MS: f64 = 150.0;
const MIN_TARGET_MS: f64 = 20.0;

pub struct NetworkPublisher {
    base: BaseAudioPublisher,
    datagram_recv: Datagram,
    decoder: OpusDecoder,
    jitter: JitterBuffer<FRAME_SIZE>,
    network_stats: NetworkStats,
    sender: AudioPublisher,
}

impl NetworkPublisher {
    pub fn new(datagram_recv: Datagram, decoder: OpusDecoder, sender: AudioPublisher) -> Self {
        Self {
            base: BaseAudioPublisher::new(OPUS_SAMPLE_RATE, Channels::Mono),
            datagram_recv,
            decoder,
            jitter: JitterBuffer::<FRAME_SIZE>::new(),
            network_stats: NetworkStats::new(),
            sender,
        }
    }
}

impl AudioPublisherTrait for NetworkPublisher {
    fn sample_rate(&self) -> u32 {
        self.base.sample_rate()
    }

    fn channels(&self) -> Channels {
        self.base.channels()
    }
}

impl AudioComponent for NetworkPublisher {
    type Error = Error;

    fn run(&mut self) -> Result<()> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| Error::Runtime(e.to_string()))?;

        self.base.set_running(true);

        rt.block_on(async {
            let mut last_target_update = Instant::now();
            let mut bytes = BytesMut::with_capacity(FRAME_SIZE * 4);

            while self.base.is_running() {
                match tokio::time::timeout(Duration::from_millis(100), self.datagram_recv.receive())
                    .await
                {
                    Ok(Some(dgram)) => {

                        match dgram.typ {
                            DatagramType::Heartbeat => {
                                // Измеряем RTT
                                if dgram.data.len() >= 8 {
                                    let mut bytes = [0u8; 8];
                                    bytes.copy_from_slice(&dgram.data[..8]);
                                    let sent_nanos = u64::from_le_bytes(bytes);

                                    let sent_time = UNIX_EPOCH + Duration::from_nanos(sent_nanos);
                                    let now = SystemTime::now();

                                    if let Ok(elapsed) = now.duration_since(sent_time) {
                                        let rtt_ms = elapsed.as_secs_f64() * 1000.0;
                                        self.network_stats.update(rtt_ms);

                                        // Адаптируем jitter buffer
                                        if last_target_update.elapsed()
                                            > Duration::from_millis(TARGET_UPDATE_INTERVAL_MS)
                                        {
                                            let current_target = self.jitter.target_ms();
                                            let optimal_target = self.network_stats.avg_delay_ms()
                                                + self.network_stats.jitter_ms() * 2.0
                                                + 20.0;
                                            let clamped_target =
                                                optimal_target.clamp(MIN_TARGET_MS, MAX_TARGET_MS);

                                            if (clamped_target - current_target).abs()
                                                > MIN_CHANGE_MS
                                            {
                                                let new_frames = (clamped_target / 20.0) as usize;
                                                self.jitter.set_target_delay_smooth(new_frames);

                                                info!(
                                                    "🔄 Jitter target: {:.0}ms → {:.0}ms (RTT: {:.1}ms, jitter: {:.1}ms)",
                                                    current_target,
                                                    clamped_target,
                                                    self.network_stats.avg_delay_ms(),
                                                    self.network_stats.jitter_ms()
                                                );
                                            }
                                            last_target_update = Instant::now();
                                        }
                                    }
                                }
                            }
                            DatagramType::Voice => {
                                // Декодируем Opus
                                if let Ok((decoded, bytes)) = self.decoder.decode_bytes::<FRAME_SIZE>(&dgram.data, &mut bytes) {
                                    let frame = AudioFrame {
                                        samples: bytes,
                                        sample_rate: OPUS_SAMPLE_RATE,
                                        channels: Channels::Mono,
                                        timestamp: dgram.timestamp as u64,
                                        seq: dgram.sequence,
                                        typ: AudioFormat::F32,
                                        identity: dgram.identity
                                    };

                                    if decoded == FRAME_SIZE {
                                        self.jitter.push(frame);
                                    }
                                }

                                // Забираем из джиттера и публикуем
                                while let Some(frame) = self.jitter.pop() {
                                    let _ = self.sender.publish(
                                        frame,
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                    Ok(None) => break,
                    Err(_) => continue,
                }
            }
        });

        self.base.set_running(false);
        Ok(())
    }

    fn stop(&mut self) {
        self.base.set_running(false);
    }

    fn is_running(&self) -> bool {
        self.base.is_running()
    }

    fn display_name() -> &'static str {
        "Network Publisher"
    }
}
