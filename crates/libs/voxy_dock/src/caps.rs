//! Возможности компонента и правила слотов. Чистые данные — живут в [`CapsTable`].

use egui::Vec2;
use rustc_hash::FxHashMap;
use voxy_common::str::SharedStr;

use crate::ids::*;
use crate::payload::*;

/// Куда компонент можно встроить как ребёнка.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Embeddable {
    /// Только вкладка/сплит (Chats, Voice…).
    No,
    Anywhere,
    /// Только в перечисленные типы хозяев (Player → Chats, ChatThread).
    OnlyIn(&'static [ComponentType]),
}

/// Что принимает слот.
#[derive(Clone, Copy)]
pub enum AcceptRule {
    Any,
    Types(&'static [ComponentType]),
    Payload(fn(&DragPayload) -> bool),
}

/// Что произойдёт при drop-е в слот.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropPolicy {
    /// Только событие хозяину (`DroppedOnSlot`): «user-joined», «пригласить». Ничего не переносится.
    Notify,
    /// Событие + компонент удаляется из дерева (хозяин «съел» его).
    Consume,
    /// Встроить как вкладку во вложенное пространство слота (`SlotKind::Embed`).
    Embed,
    /// Как `Embed`, но полный слот не отклоняет drop: прежние жильцы уходят вкладками в root,
    /// новый занимает место («умная замена»). Имеет смысл с `max_children: Some(n)`.
    Replace,
}

#[derive(Clone, Copy, Debug)]
pub enum SlotKind {
    /// Область встраивания: внутри живёт отдельная dock-панель (вкладки, сплиты, ресайз, drag).
    Embed {
        min_size: Vec2,
        empty: EmptyBehavior,
    },
    /// Область-приёмник: без собственного дерева, только реакция на drop.
    DropArea,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EmptyBehavior {
    /// Показывать плейсхолдер «Перетащите сюда…».
    Placeholder(&'static str),
    /// Схлопнуть область, пока она пуста.
    Collapse,
}

/// Что делать, если слот не принимает перетаскиваемое.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OnReject {
    /// Не мешать: drop проваливается к панели под слотом (обычный split).
    FallThrough,
    /// Подсветить красным и заблокировать drop (с сообщением).
    Block(&'static str),
}

/// Подсказка, которую слот показывает над собой во время перетаскивания.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hint {
    pub text: SharedStr,
    pub tone: Tone,
}

impl Hint {
    #[inline]
    pub const fn neutral(text: &'static str) -> Self {
        Self {
            text: SharedStr::from_static(text),
            tone: Tone::Neutral,
        }
    }

    #[inline]
    pub const fn allowed(text: &'static str) -> Self {
        Self {
            text: SharedStr::from_static(text),
            tone: Tone::Allowed,
        }
    }

    #[inline]
    pub const fn denied(text: &'static str) -> Self {
        Self {
            text: SharedStr::from_static(text),
            tone: Tone::Denied,
        }
    }

    #[inline]
    pub const fn new_static(text: &'static str, tone: Tone) -> Self {
        Self {
            text: SharedStr::from_static(text),
            tone,
        }
    }

    #[inline]
    pub fn new(text: impl Into<SharedStr>, tone: Tone) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Neutral,
    Allowed,
    Denied,
}

impl Tone {
    #[inline]
    pub const fn static_hint(self, text: &'static str) -> Hint {
        match self {
            Tone::Neutral => Hint::neutral(text),
            Tone::Allowed => Hint::allowed(text),
            Tone::Denied => Hint::denied(text),
        }
    }
}

/// Контекст для подсказки: кто тащится и куда.
pub struct HintCx<'a> {
    pub payload: &'a DragPayload,
    pub dragged: Option<ComponentRef>,
    pub host: &'a Component,
}

#[derive(Clone, Copy)]
pub struct SlotSpec {
    pub name: SlotName,
    pub kind: SlotKind,
    pub accepts: AcceptRule,
    pub policy: DropPolicy,
    pub on_reject: OnReject,
    pub max_children: Option<usize>,
    pub hint: fn(&HintCx<'_>) -> Hint,
}

/// Как рисуется компонент внутри пространства.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Presentation {
    /// Вкладка в Stack с таб-баром.
    Tab,
    /// Одиночная панель с тонкой шапкой-ручкой.
    Leaf,
    /// Встроенный внутрь другого компонента: компактная шапка + «вынести во вкладку».
    Embedded,
}

/// Кто рисует шапку компонента и делает её ручкой перетаскивания.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum HeaderMode {
    /// Шапку (заголовок, ×, ↗, grip) рисует dock и она же служит ручкой.
    #[default]
    Dock,
    /// Шапку рисует сам компонент через `ComponentCx::header`; dock отдаёт ему всю карточку.
    Custom,
}

#[derive(Clone, Copy)]
pub struct Caps {
    pub draggable: bool,
    pub closable: bool,
    /// Не более одного экземпляра в мире (Voice, Camera…).
    pub singleton: bool,
    pub embeddable: Embeddable,
    pub slots: &'static [SlotSpec],
    pub header: HeaderMode,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            draggable: true,
            closable: true,
            singleton: false,
            embeddable: Embeddable::No,
            slots: &[],
            header: HeaderMode::Dock,
        }
    }
}

impl Caps {
    pub fn slot(&self, name: SlotName) -> Option<&SlotSpec> {
        self.slots.iter().find(|s| s.name == name)
    }
}

/// Таблица возможностей компонентов (не зависит от egui/UI-состояния).
#[derive(Clone, Default)]
pub struct CapsTable {
    map: FxHashMap<ComponentType, Caps>,
}

impl CapsTable {
    pub fn insert(&mut self, ty: ComponentType, caps: Caps) {
        self.map.insert(ty, caps);
    }

    pub fn get(&self, ty: ComponentType) -> Option<Caps> {
        self.map.get(&ty).copied()
    }
}
