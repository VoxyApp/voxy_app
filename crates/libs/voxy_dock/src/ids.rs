//! Идентификаторы и описание компонента. Только данные — без egui, без поведения.

use std::fmt;

/// Стабильный id живого компонента (назначает [`crate::DockWorld`] при вставке).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ComponentId(pub u32);

impl ComponentId {
    pub const NONE: Self = Self(0);

    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

impl From<ComponentId> for egui::Id {
    fn from(id: ComponentId) -> Self {
        egui::Id::new(("voxy_dock_comp", id.0))
    }
}

/// Пространство = одно дерево раскладки: корневое или вложенное (в слот компонента).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SpaceId(pub u32);

impl SpaceId {
    pub const ROOT: Self = Self(0);
}

#[cfg(feature = "serde")]
fn intern_static_str(s: String) -> &'static str {
    use rustc_hash::FxHashSet;
    use std::sync::{Mutex, OnceLock};

    static POOL: OnceLock<Mutex<FxHashSet<&'static str>>> = OnceLock::new();
    let pool = POOL.get_or_init(|| Mutex::new(FxHashSet::default()));
    let mut guard = pool.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&existing) = guard.get(s.as_str()) {
        return existing;
    }
    let leaked: &'static str = Box::leak(s.into_boxed_str());
    guard.insert(leaked);
    leaked
}

macro_rules! static_str_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize))]
        pub struct $name(pub &'static str);

        #[cfg(feature = "serde")]
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let s = <String as serde::Deserialize>::deserialize(deserializer)?;
                Ok(Self(intern_static_str(s)))
            }
        }
    };
}

static_str_id!(
    /// Имя области внутри компонента-хозяина: "dock", "participants", "side"…
    SlotName
);

static_str_id!(
    /// Тип компонента ("chats", "chat_thread", "player", "voice"…).
    ComponentType
);

static_str_id!(
    /// Имя узла для ссылок внутри раскладки/шагов ("main", "right-col").
    Anchor
);

/// Описание компонента БЕЗ id — то, из чего строятся раскладки, шаги и снимки.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ComponentRef {
    pub ty: ComponentType,
    /// Параметр экземпляра (chat_id, channel_id …); 0 — «без параметра».
    pub arg: u64,
}

impl ComponentRef {
    pub const fn new(ty: ComponentType, arg: u64) -> Self {
        Self { ty, arg }
    }
}

impl fmt::Display for ComponentRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.arg == 0 {
            write!(f, "{}", self.ty.0)
        } else {
            write!(f, "{}({})", self.ty.0, self.arg)
        }
    }
}

/// Живой компонент в дереве.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Component {
    pub id: ComponentId,
    pub r#ref: ComponentRef,
}

impl Component {
    pub const fn new(id: ComponentId, r#ref: ComponentRef) -> Self {
        Self { id, r#ref }
    }

    pub const fn ty(&self) -> ComponentType {
        self.r#ref.ty
    }
}
