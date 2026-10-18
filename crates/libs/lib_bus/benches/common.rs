//! Общие типы и хелперы для бенчмарков.
//!
//! Не тестирует реальный звук — payload упрощён, чтобы измерять именно шину.

#![allow(dead_code)]

use lib_utils::time::Duration;

use lib_bus::prelude::*;
use lib_protocol::bytes::Bytes;
use lib_protocol::{Identity, Slot, Ssrc};
use lib_thread::Priority;

// ============================================================
// Payload
// ============================================================

#[derive(Debug, Clone)]
pub struct AudioFrame {
    pub samples: Bytes,
    pub sample_rate: u32,
    pub channels: u16,
    /// Монотонное время публикации (для замера end-to-end latency).
    pub sent_at: Duration,
    pub seq: u32,
    pub identity: Identity,
}

impl Default for AudioFrame {
    fn default() -> Self {
        Self {
            samples: Bytes::new(),
            sample_rate: 48_000,
            channels: 2,
            sent_at: Duration::ZERO,
            seq: 0,
            identity: Identity(Ssrc(0), Slot(0)),
        }
    }
}

impl AudioFrame {
    /// Frame с реалистичным размером буфера (480 f32 = 1920 байт).
    pub fn with_buffer(seq: u32, sent_at: Duration) -> Self {
        let samples: Vec<f32> = vec![0.0; 480];
        let bytes = Bytes::copy_from_slice(f32_slice_to_bytes(&samples));
        Self {
            samples: bytes,
            sample_rate: 48_000,
            channels: 2,
            sent_at,
            seq,
            identity: Identity(Ssrc(1), Slot(1)),
        }
    }
}

#[inline(always)]
pub const fn f32_slice_to_bytes(samples: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(samples.as_ptr() as *const u8, samples.len() * 4) }
}

#[inline(always)]
pub const fn bytes_to_f32_slice(bytes: &[u8]) -> &[f32] {
    unsafe { std::slice::from_raw_parts(bytes.as_ptr() as *const f32, bytes.len() / 4) }
}

// ============================================================
// BusKind
// ============================================================

#[derive(Debug, Clone)]
pub enum AudioCtl {
    SetVolume(f32),
    Mute(bool),
}

impl BusKind for AudioFrame {
    const CHANNEL_CAPACITY: usize = 1024;
    const DATA_WEIGHT: u32 = 1;
    const COMMAND_CAPACITY: usize = 16;
    const COMMAND_WEIGHT: u32 = 256;
    const THREAD_PRIORITY: Priority = Priority::Highest;
    type InnerCommand = AudioCtl;
}

// ============================================================
// Алиасы
// ============================================================

pub type AudioBus = Bus<AudioFrame>;
pub type AudioBusHandler = BusHandler<AudioFrame>;
pub type AudioPublisher = PublisherSender<AudioFrame>;
pub type AudioStream = BusReceiver<AudioFrame>;

// ============================================================
// Хелперы
// ============================================================

/// Создать `Identity` для паблишера по индексу.
pub fn pub_identity(idx: usize) -> Identity {
    Identity(Ssrc(1 + idx as u32), Slot(1))
}

/// Создать `Identity` для подписчика по индексу.
/// Сдвиг 0x8000, чтобы не пересекаться с паблишерами.
pub fn sub_identity(idx: usize) -> Identity {
    Identity(Ssrc(0x8000 + idx as u32), Slot(1))
}

/// Топология для бенчмарка: N паблишеров, M подписчиков на каждого.
pub struct Topology {
    pub bus: AudioBusHandler,
    pub publishers: Vec<AudioPublisher>,
    pub streams: Vec<AudioStream>,
    pub subs_per_pub: usize,
}

impl Topology {
    /// `publishers` — число паблишеров, `subs_per_pub` — подписчиков на каждого.
    pub fn new(publishers: usize, subs_per_pub: usize) -> Self {
        let bus = AudioBus::spawn();

        let mut pubs = Vec::with_capacity(publishers);
        let mut streams = Vec::with_capacity(publishers * subs_per_pub);

        for p in 0..publishers {
            let pub_id = pub_identity(p);
            let sender = bus.add_publisher(pub_id).expect("add_publisher");
            pubs.push(sender);

            for s in 0..subs_per_pub {
                // уникальный sub_id на всю топологию
                let sub_id = sub_identity(p * subs_per_pub + s);
                let stream = bus.add_subscriber(pub_id, sub_id).expect("add_subscriber");
                streams.push(stream);
            }
        }

        Self {
            bus,
            publishers: pubs,
            streams,
            subs_per_pub,
        }
    }

    /// Сколько всего подписчиков.
    pub fn total_subscribers(&self) -> usize {
        self.publishers.len() * self.subs_per_pub
    }

    /// Опустошить все буферы подписчиков (чтобы следующий прогон начинался чисто).
    pub fn drain(&self) {
        for stream in &self.streams {
            while stream.try_recv().is_ok() {}
        }
    }

    /// Остановить шину (в Drop тоже сработает, но явнее).
    pub fn shutdown(self) {
        self.bus.shutdown();
    }
}
