use crate::bus::kind::AudioStream;
use crate::bus::{AudioComponent, Error, Result};
use crate::converters::AudioPipeline;
use crate::{
    encoder::{opus::OpusEncoder, AudioEncoder},
    OPUS_MAX_PACKET_SIZE,
};
use lib_protocol::{Identity, Slot, Ssrc};
use lib_transport::datagram::{Datagram, DatagramFlags, DatagramType};
use lib_utils::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tracing::{debug, warn};

const HEARTBEAT_INTERVAL_MS: u64 = 1000;
const MAX_FRAME_SIZE: usize = 3840; // 96kHz * 20ms * 2ch

pub struct NetworkSubscriber {
    receiver: AudioStream,
    datagram_send: Datagram,
    encoder: OpusEncoder,
    pipeline: AudioPipeline,
    running: Arc<AtomicBool>,
}

impl NetworkSubscriber {
    pub fn new(
        receiver: AudioStream,
        datagram_send: Datagram,
        encoder: OpusEncoder,
        pipeline: AudioPipeline,
    ) -> Result<Self> {
        Ok(Self {
            receiver,
            datagram_send,
            encoder,
            pipeline,
            running: Arc::new(AtomicBool::new(false)),
        })
    }
}

impl AudioComponent for NetworkSubscriber {
    type Error = Error;

    fn run(&mut self) -> Result<()> {
        let capture_frame_size = OPUS_CAPTURE_FRAME_SIZE * 2;
        let mut f32_buffer = [0.0f32; MAX_FRAME_SIZE];
        let mut opus_buffer = [0u8; OPUS_MAX_PACKET_SIZE];
        let mut output = [0.0f32; 8192];
        let mut frames_sent = 0u64;
        let mut last_heartbeat = Instant::now();

        self.running.store(true, Ordering::Relaxed);

        while self.running.load(Ordering::Relaxed) {
            // Отправляем heartbeat каждую секунду
            if last_heartbeat.elapsed() >= Duration::from_millis(HEARTBEAT_INTERVAL_MS) {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos() as u64;

                let _ = self.datagram_send.send(
                    &now.to_le_bytes(),
                    DatagramFlags::empty(),
                    DatagramType::Heartbeat,
                    Identity(Ssrc(0), Slot(0)),
                );
                last_heartbeat = Instant::now();
            }

            // Отправляем аудио
            if let Ok(frame) = self.receiver.recv() {
                let samples = frame.write_f32_into(&mut f32_buffer[..capture_frame_size]);

                if samples == capture_frame_size {
                    if let Some(frame_data) =
                        self.pipeline.process(&f32_buffer[..samples], &mut output)
                    {
                        if let Ok(encoded) = self.encoder.encode(frame_data, &mut opus_buffer) {
                            match self
                                .datagram_send
                                .send_opus(&opus_buffer[..encoded], frame.identity)
                            {
                                Ok(_) => {
                                    frames_sent += 1;
                                    if frames_sent % 250 == 0 {
                                        debug!("📤 Sent {} frames", frames_sent);
                                    }
                                }
                                Err(e) => warn!("Failed to send packet: {}", e),
                            }
                        }
                    }
                }
            }
        }

        self.running.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn stop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    fn display_name() -> &'static str {
        "Network Subscriber"
    }
}
