//! `BusKind` для `VoiceControlEvent` + aliases шины событий.

use lib_bus::prelude::*;
use lib_thread::Priority;

use super::VoiceControlEvent;

// ============================================================
// BusKind
// ============================================================

impl BusKind for VoiceControlEvent {
    /// Control-события редкие (единицы в минуту на комнату),
    /// но канал bounded — единственная защита от backpressure.
    /// 4096 даёт запас на час зависания клиента.
    const CHANNEL_CAPACITY: usize = 4096;

    /// 16 команд в очереди координатора — с запасом.
    const COMMAND_CAPACITY: usize = 16;

    /// Control-plane не должен конкурировать с голосом за CPU.
    const THREAD_PRIORITY: Priority = Priority::Normal;

    /// Per-publisher control для voice не нужен — все управляющие
    /// потоки идут через `BusCommand` + `VoiceControlEvent`.
    /// Когда появится видео — здесь будет `VideoInnerCommand`.
    type InnerCommand = ();
}

// ============================================================
// Aliases
// ============================================================

pub type EventBus = Bus<VoiceControlEvent>;
pub type EventBusHandler = BusHandler<VoiceControlEvent>;
pub type EventBusSender = BusSender<VoiceControlEvent>;
pub type EventPublisher = PublisherSender<VoiceControlEvent>;
pub type EventStreamAsync = BusReceiverAsync<VoiceControlEvent>;
