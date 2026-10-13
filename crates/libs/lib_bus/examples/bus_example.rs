//! Пример использования универсальной двухуровневой шины.
//!
//! Весь прикладной слой (AudioFrame, AudioCtl, алиасы) живёт прямо здесь.
//! Payload — упрощённый, чтобы тестировать именно механику шины.

use lib_bus::prelude::*;
use lib_protocol::{Identity, Slot, Ssrc, bytes::Bytes};
use lib_thread::Priority;
use tracing_subscriber::{
    EnvFilter, fmt::format::FmtSpan, layer::SubscriberExt, util::SubscriberInitExt,
};

#[cfg(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
))]
use tokio_with_wasm as tokio;

#[cfg(not(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
)))]
use tokio;

// ============================================================
// 1. Payload: AudioFrame
// ============================================================

#[derive(Debug, Clone)]
pub struct AudioFrame {
    pub samples: Bytes,
    pub sample_rate: u32,
    pub channels: u16,
    pub timestamp: u64,
    pub seq: u32,
    pub identity: Identity,
}

impl Default for AudioFrame {
    fn default() -> Self {
        Self {
            samples: Bytes::new(),
            sample_rate: 48_000,
            channels: 2,
            timestamp: 0,
            seq: 0,
            identity: Identity(Ssrc(0), Slot(0)),
        }
    }
}

// ============================================================
// 2. Внутренние команды шины
// ============================================================

#[derive(Debug, Clone)]
pub enum AudioCtl {
    SetVolume(f32),
    Mute(bool),
    Reset,
}

// ============================================================
// 3. Привязка AudioFrame к универсальной шине
// ============================================================

impl BusKind for AudioFrame {
    const CHANNEL_CAPACITY: usize = 256;
    const DATA_WEIGHT: u32 = 1;
    const COMMAND_CAPACITY: usize = 16;
    const COMMAND_WEIGHT: u32 = 256;
    const THREAD_PRIORITY: Priority = Priority::Highest;
    type InnerCommand = AudioCtl;
}

// Алиасы для краткости.
type AudioBus = Bus<AudioFrame>;
type AudioBusHandler = BusHandler<AudioFrame>;
type AudioPublisher = PublisherSender<AudioFrame>;
type AudioStream = BusReceiver<AudioFrame>;

// ============================================================
// 4. Пример
// ============================================================

fn main() -> Result<()> {
    // logging
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_target(true)
        .with_timer(tracing_subscriber::fmt::time::uptime())
        .init();

    // 1. Запускаем шину.
    let bus: AudioBusHandler = AudioBus::spawn();

    // 2. Регистрируем паблишера.
    let pub_id = Identity(Ssrc(1), Slot(1));
    let publisher: AudioPublisher = bus.add_publisher(pub_id)?;

    // 3. Подписываемся.
    let sub_id = Identity(Ssrc(2), Slot(1));
    let subscriber: AudioStream = bus.add_subscriber(pub_id, sub_id)?;

    // 4. Публикуем данные (низкий приоритет).
    for seq in 0..10u32 {
        let frame = AudioFrame {
            seq,
            timestamp: seq as u64 * 10,
            ..Default::default()
        };
        publisher.publish(frame).map_err(|_| Error::SendFailed)?;
    }

    // 5. Отправляем внутреннюю команду (высокий приоритет).
    publisher
        .send_command(AudioCtl::SetVolume(0.5))
        .map_err(|_| Error::SendFailed)?;

    // 6. Читаем на стороне подписчика.
    for _ in 0..10 {
        let frame = subscriber.recv().map_err(|_| Error::ChannelClosed)?;
        println!("got frame: seq={}, ts={}", frame.seq, frame.timestamp);
    }

    // 7. Отписка и удаление паблишера.
    bus.remove_subscriber(pub_id, sub_id)?;
    bus.remove_publisher(pub_id)?;

    // 8. Остановка. `Drop` сделает то же самое, если забыть.
    bus.shutdown();
    Ok(())
}
