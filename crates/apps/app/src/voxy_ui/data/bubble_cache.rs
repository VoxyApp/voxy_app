//! Кэш геометрии пузырей сообщений: пузырь, до которого не дотянулся указатель и который не
//! менялся, воспроизводится из сохранённых фигур, без раскладки текста и виджетов.

use egui::{Pos2, Rect, Vec2};
use lib_protocol::identifiers::MessageId;
use voxy_dock::panel_cache::PanelCache;

/// Ключ записи: сообщение и ширина (в пикселях), на которую оно разложено, — панели разной
/// ширины не вытесняют друг друга.
pub type BubbleKey = (MessageId, u32);

/// Что нужно знать при воспроизведении, кроме самих фигур.
#[derive(Clone, Copy, Debug)]
pub struct BubblePlacement {
    /// Где был курсор раскладки при записи: фигуры сдвигаются на разницу с текущим.
    pub origin: Pos2,
    /// Прямоугольник пузыря относительно `origin` (хитбокс для ПКМ и тапа).
    pub rel_rect: Rect,
    /// Сколько места занимает строка сообщения целиком.
    pub used: Vec2,
    /// Область просмотра на момент записи.
    pub clip: Rect,
}

pub type BubbleCache = PanelCache<BubbleKey, (), BubblePlacement>;
