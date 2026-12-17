//! Статическая конфигурация домена медиа-движка (`EngineKind`).
//!
//! Повторяет паттерн `BusKind` из `lib_bus`: компилятор разворачивает
//! `Engine<K, N>` под каждый конкретный `K` без `match` и без `vtable`.

use lib_bus::OverflowPolicy;
use lib_thread::Priority;

use super::bus::{AUDIO_CHANNEL_CAPACITY, AUDIO_OVERFLOW_POLICY};
use super::frame::PcmFrame;
use super::node::{AudioPrepareCtx, AudioProcessCtx};
use super::route::DataType;

/// Статический контракт типа данных и политик одного медиа-движка.
pub trait EngineKind: 'static {
    /// Тип кадра/пакета, который ходит по рёбрам графа.
    ///
    /// Примеры: `PcmFrame` (аудио), `VideoFrame` (видео), `FileChunk` (файлы).
    type Frame: Clone + Send + 'static;

    /// Тип выходного буфера/среза в [`Node::process`](super::node::Node::process).
    ///
    /// Для PCM-аудио это `[f32]` (передаётся `&mut [f32]` из `FramePool`).
    type Output: ?Sized;

    /// Контекст подготовки узла на control-потоке.
    type PrepareCtx: Copy + Send + 'static;

    /// Контекст обработки одного кадра на RT-пути.
    type ProcessCtx: Copy + Send + 'static;

    /// Дефолтная ёмкость очереди подписчика для этого домена.
    const CHANNEL_CAPACITY: usize;

    /// Политика переполнения по умолчанию.
    const OVERFLOW_POLICY: OverflowPolicy;

    /// Приоритет потока, в котором исполняется тик движка.
    const THREAD_PRIORITY: Priority;

    /// Количество слотов в пуле по умолчанию (`1..=64` для bitmask-пула).
    const DEFAULT_POOL_SLOTS: usize;

    /// Открытый идентификатор типа данных на портах (`PortSpec::ty`).
    const DATA_TYPE: DataType;
}

/// Домен несжатого аудио PCM (жёсткий RT-профиль, 0 аллокаций на горячем тике).
pub struct AudioPcmKind;

impl EngineKind for AudioPcmKind {
    type Frame = PcmFrame;
    type Output = [f32];
    type PrepareCtx = AudioPrepareCtx;
    type ProcessCtx = AudioProcessCtx;
    const CHANNEL_CAPACITY: usize = AUDIO_CHANNEL_CAPACITY;
    const OVERFLOW_POLICY: OverflowPolicy = AUDIO_OVERFLOW_POLICY;
    const THREAD_PRIORITY: Priority = Priority::Highest;
    const DEFAULT_POOL_SLOTS: usize = 16;
    const DATA_TYPE: DataType = DataType::AUDIO_PCM;
}
