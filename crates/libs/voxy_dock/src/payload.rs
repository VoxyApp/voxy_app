//! Что тащим, что произойдёт, что показываем и о чём сообщаем.

use egui::Rect;

use crate::caps::{Hint, Tone};
use crate::ids::*;

/// Тащить можно не только вкладки: пользователя из списка, файл, сообщение.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DragPayload {
    Component(ComponentId),
    User(u64),
    File(u64),
    Message(u128),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
    /// Центр панели: добавить вкладкой в её `Stack`.
    Center,
}

/// Что произойдёт, если отпустить сейчас. Из него строится и подсветка, и подпись, и операция.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropIntent {
    Split {
        space: SpaceId,
        near: ComponentId,
        edge: Edge,
    },
    Tab {
        space: SpaceId,
        near: ComponentId,
    },
    Embed {
        host: ComponentId,
        slot: SlotName,
    },
    Notify {
        host: ComponentId,
        slot: SlotName,
    },
}

/// Подсветка при наведении: «простой» drop на панель = split, над слотом = подсветка слота + подпись.
#[derive(Clone, Debug)]
pub struct DropPreview {
    pub rect: Rect,
    pub intent: DropIntent,
    pub label: Option<Hint>,
    pub tone: Tone,
    pub allowed: bool,
}

/// Результат операции — хозяин слота получает его в `on_dock_event`, shell маршрутизирует в шину.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockEvent {
    Moved {
        id: ComponentId,
        to: SpaceId,
    },
    Embedded {
        host: ComponentId,
        slot: SlotName,
        id: ComponentId,
    },
    Released {
        host: ComponentId,
        slot: SlotName,
        id: ComponentId,
    },
    DroppedOnSlot {
        host: ComponentId,
        slot: SlotName,
        payload: DragPayload,
    },
    Closed {
        id: ComponentId,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropError {
    NotAccepted,
    WouldCreateCycle,
    DepthLimit,
    Singleton,
    SlotFull,
    UnknownTarget,
    UnknownType,
    UnknownSlot,
    SelfTarget,
    NotClosable,
}
