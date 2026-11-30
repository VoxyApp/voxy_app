use crate::voxy_ui::dock::context::TabId;

/// Куда разбить при drag-to-edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropEdge {
    Left,
    Right,
    Top,
    Bottom,
    Center, // встроить как вкладку в Stack
}

impl Default for DropEdge {
    fn default() -> Self {
        DropEdge::Center
    }
}

/// Результат drop-а — что сделать с деревом.
#[derive(Clone, Debug)]
pub struct DropAction {
    pub dragged: Component,
    pub target_kind: ComponentKind,
    pub edge: DropEdge,
}

/// Именованная поверхность — ключ для доступа к вложенным деревьям.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub enum SurfaceKey {
    Main,
    Chat(u64),
    Player,
    Popup,
}

/// Компонент — единица содержимого в дереве узлов.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Component {
    pub id: TabId,
    pub kind: ComponentKind,
    /// Режим отображения:
    /// - `Page` — вкладка в Stack с шапкой (таб-баром), клик переключает
    /// - `Embedded` — встроенный блок без таб-бара, шапка тонкая, за неё тянем
    pub display: DisplayMode,
}

/// Режим отображения компонента.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub enum DisplayMode {
    /// Обычная вкладка — показывается в таб-баре Stack, клик переключает
    Page,
    /// Встроенный блок — рендерится inline внутри Container/Split,
    /// без таб-бара; тонкая шапка (20px) за которую перетаскиваем
    Embedded,
}

impl Default for DisplayMode {
    fn default() -> Self {
        DisplayMode::Page
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub enum ComponentKind {
    Chats,
    ChatThread(u64),
    Notifications,
    Profile,
    GroupProfile(u64),
    Voice,
    #[cfg(not(target_arch = "wasm32"))]
    Camera,
    #[cfg(target_os = "linux")]
    Screen,
    UiKit,
    MediaPlayer {
        chat_id: Option<u64>,
    },
    /// Контейнер — может содержать другие компоненты (2-3 уровень вложенности)
    Container {
        title: String,
    },
}

impl Component {
    pub fn new(kind: ComponentKind) -> Self {
        Self {
            id: TabId::next(),
            kind,
            display: DisplayMode::default(),
        }
    }

    pub fn embedded(kind: ComponentKind) -> Self {
        Self {
            id: TabId::next(),
            kind,
            display: DisplayMode::Embedded,
        }
    }

    pub fn page(kind: ComponentKind) -> Self {
        Self {
            id: TabId::next(),
            kind,
            display: DisplayMode::Page,
        }
    }

    pub fn with_id(mut self, id: TabId) -> Self {
        self.id = id;
        self
    }

    pub fn label(&self) -> String {
        match &self.kind {
            ComponentKind::Chats => "Чаты".into(),
            ComponentKind::ChatThread(id) => format!("Чат #{id}"),
            ComponentKind::Notifications => "Уведомления".into(),
            ComponentKind::Profile => "Профиль".into(),
            ComponentKind::GroupProfile(id) => format!("Группа #{id}"),
            ComponentKind::Voice => "Голос / Звонок".into(),
            #[cfg(not(target_arch = "wasm32"))]
            ComponentKind::Camera => "Камера".into(),
            #[cfg(target_os = "linux")]
            ComponentKind::Screen => "Экран".into(),
            ComponentKind::UiKit => "Гайдлайн".into(),
            ComponentKind::MediaPlayer { .. } => "Плеер".into(),
            ComponentKind::Container { title } => title.clone(),
        }
    }

    /// Может ли этот компонент быть контейнером для других?
    pub fn is_embeddable(&self) -> bool {
        matches!(
            &self.kind,
            ComponentKind::Chats
                | ComponentKind::ChatThread(_)
                | ComponentKind::Profile
                | ComponentKind::GroupProfile(_)
                | ComponentKind::Container { .. }
        )
    }

    /// Можно ли перетащить этот компонент?
    pub fn is_draggable(&self) -> bool {
        true // все компоненты перетаскиваются в новой системе
    }

    pub fn container(title: String) -> Self {
        Self::new(ComponentKind::Container { title })
    }

    pub fn from_screen(screen: &crate::voxy_ui::AppScreen) -> Self {
        use crate::voxy_ui::AppScreen;
        let kind = match screen {
            AppScreen::Login
            | AppScreen::TwoFactor
            | AppScreen::Register
            | AppScreen::Loading
            | AppScreen::Chats
            | AppScreen::Servers
            | AppScreen::Search => ComponentKind::Chats,
            AppScreen::ChatThread(id) => ComponentKind::ChatThread(*id),
            AppScreen::Notifications => ComponentKind::Notifications,
            AppScreen::Profile => ComponentKind::Profile,
            AppScreen::GroupProfile(id) => ComponentKind::GroupProfile(*id),
            AppScreen::Voice => ComponentKind::Voice,
            #[cfg(not(target_arch = "wasm32"))]
            AppScreen::Camera => ComponentKind::Camera,
            #[cfg(target_os = "linux")]
            AppScreen::Screen => ComponentKind::Screen,
            AppScreen::UiKit => ComponentKind::UiKit,
        };
        Self::new(kind)
    }
}
