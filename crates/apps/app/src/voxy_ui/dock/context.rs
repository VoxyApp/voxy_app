use rustc_hash::FxHashMap;
use std::fmt;

/// Уникальный идентификатор вкладки — u32, без аллокаций.
///
/// Заменяет `egui::Id` (который внутри u64, но `egui::Id::new("...")`
/// аллоцирует String при создании из &str). TabId — это просто u32,
/// Copy, repr(transparent), как TenantId в lib_protocol.
///
/// Генерируется через `TabId::next()` (атомарный счётчик) или
/// `TabId::from_u32(n)` для детерминированных (например, chat_id).
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId {
    value: u32,
}

impl TabId {
    /// Sentinel — нет вкладки
    pub const NONE: Self = Self { value: 0 };

    /// Создать из сырого u32 (для десериализации, восстановления)
    pub const fn from_u32(value: u32) -> Self {
        Self { value }
    }

    /// Детерминированный id для чата — chat_id в младших 24 битах,
    /// тип в старших 8 битах. Без аллокаций, без атомика.
    pub const fn for_chat(chat_id: u64) -> Self {
        // chat_id обрезаем до 24 бит (реальные id < 2^24)
        let low = (chat_id & 0xFFFFFF) as u32;
        Self { value: low | (1 << 24) }
    }

    pub const fn for_surface(surface: u32) -> Self {
        Self { value: surface | (2 << 24) }
    }

    pub const fn as_u32(self) -> u32 {
        self.value
    }

    /// Следующий уникальный id (атомарный счётчик, без аллокаций)
    pub fn next() -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(1);
        Self {
            value: COUNTER.fetch_add(1, Ordering::Relaxed),
        }
    }
}

impl Default for TabId {
    fn default() -> Self {
        Self::NONE
    }
}

impl fmt::Debug for TabId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TabId({})", self.value)
    }
}

impl fmt::Display for TabId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "t_{}", self.value)
    }
}

impl From<u32> for TabId {
    fn from(value: u32) -> Self {
        Self { value }
    }
}

impl From<TabId> for u32 {
    fn from(id: TabId) -> Self {
        id.value
    }
}

impl From<TabId> for egui::Id {
    fn from(id: TabId) -> Self {
        egui::Id::new(id.value)
    }
}

// ---------------------------------------------------------------------------
// TabContext — состояние одной вкладки (пер-таб контекст)
// ---------------------------------------------------------------------------

/// Выделение внутри вкладки
#[derive(Clone, Debug, Default)]
pub enum Selection {
    #[default]
    None,
    Message(u64),
    File(u64),
    User(u64),
}

/// Popup-окно, принадлежащее конкретной вкладке
#[derive(Clone, Debug)]
pub struct PopupState {
    pub kind: PopupKind,
    pub open: bool,
    pub anchor_rect: Option<[f32; 4]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PopupKind {
    UserInspector { user_id: u64 },
    FilePreview { file_id: u64 },
    EmojiPicker { message_id: u64 },
    Settings,
}

/// Специфичные данные вкладки
#[derive(Clone, Debug, Default)]
pub enum ExtraState {
    #[default]
    Empty,
    Chat {
        draft: String,
        staged_files: Vec<(String, String)>,
    },
    Voice {
        selected_channel: String,
        mic_muted: bool,
    },
    Player {
        volume: f32,
        playing: bool,
        progress: f32,
    },
}

/// Состояние одной вкладки. Живёт столько же, сколько лист в дереве.
/// При закрытии вкладки — drop (popup-окна автоматически закрываются).
#[derive(Clone, Debug, Default)]
pub struct TabContext {
    pub id: TabId,
    pub text_inputs: FxHashMap<String, String>,
    pub selection: Selection,
    pub popups: Vec<PopupState>,
    pub scroll_offset: f32,
    pub extra: ExtraState,
}

impl TabContext {
    pub fn new(id: TabId) -> Self {
        Self {
            id,
            ..Default::default()
        }
    }

    pub fn popup_open(&self, kind: PopupKind) -> bool {
        self.popups.iter().any(|p| p.kind == kind && p.open)
    }

    pub fn open_popup(&mut self, kind: PopupKind, anchor: Option<[f32; 4]>) {
        if let Some(p) = self.popups.iter_mut().find(|p| p.kind == kind) {
            p.open = true;
            p.anchor_rect = anchor;
        } else {
            self.popups.push(PopupState {
                kind,
                open: true,
                anchor_rect: anchor,
            });
        }
    }

    pub fn close_popup(&mut self, kind: PopupKind) {
        if let Some(p) = self.popups.iter_mut().find(|p| p.kind == kind) {
            p.open = false;
        }
    }
}

/// Хранилище контекстов всех вкладок. Живёт в DockState.
#[derive(Clone, Debug, Default)]
pub struct TabContextStore {
    contexts: FxHashMap<TabId, TabContext>,
}

impl TabContextStore {
    pub fn get_or_create(&mut self, id: TabId) -> &mut TabContext {
        self.contexts.entry(id).or_insert_with(|| TabContext::new(id))
    }

    pub fn get(&self, id: TabId) -> Option<&TabContext> {
        self.contexts.get(&id)
    }

    pub fn get_mut(&mut self, id: TabId) -> Option<&mut TabContext> {
        self.contexts.get_mut(&id)
    }

    pub fn remove(&mut self, id: TabId) -> Option<TabContext> {
        self.contexts.remove(&id)
    }

    pub fn len(&self) -> usize {
        self.contexts.len()
    }
}
