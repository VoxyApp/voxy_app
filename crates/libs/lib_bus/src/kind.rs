//! Трейт `BusKind` — тип данных + параметры шины.

use lib_thread::Priority;

pub trait BusKind: Clone + Send + 'static {
    /// Размер SPSC-буфера на одного подписчика.
    const CHANNEL_CAPACITY: usize;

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
