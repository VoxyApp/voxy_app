//! Трейт `BusKind` — тип данных + параметры шины.

use lib_thread::Priority;

/// Delivery policy for a subscriber whose bounded queue is full.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum OverflowPolicy {
    /// Existing lossless behavior: a slow subscriber applies backpressure.
    #[default]
    Block,
    /// Discard this event for a full subscriber; only suitable for lossy streams.
    DropNewest,
    /// Close a lagging subscription; reload a snapshot after disconnection.
    Disconnect,
}

pub trait BusKind: Clone + Send + 'static {
    /// Размер SPSC-буфера на одного подписчика.
    const CHANNEL_CAPACITY: usize;

    /// Defaults to existing blocking delivery. Snapshot consumers may select
    /// Disconnect to isolate slow subscribers without silent event loss.
    const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Block;

    /// Вес потока данных в мультиплексоре микрошины.
    /// Меньший вес = ниже приоритет. Обычно `1`.
    const DATA_WEIGHT: u32 = 1;

    /// Размер буфера команд микрошины.
    const COMMAND_CAPACITY: usize;

    /// Вес командного потока.
    /// Должен быть >> `DATA_WEIGHT`. Рекомендуется `256` (2^8).
    const COMMAND_WEIGHT: u32 = 256;

    /// Приоритет потока микрошины.
    const THREAD_PRIORITY: Priority;

    /// Дополнительные команды, специфичные для шины.
    /// Используйте `std::convert::Infallible`, если их нет.
    type InnerCommand: Send + 'static;
}
