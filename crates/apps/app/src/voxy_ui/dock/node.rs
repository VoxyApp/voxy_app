use std::collections::HashMap;

use crate::voxy_ui::dock::context::TabId;

/// Именованная поверхность — ключ для доступа к вложенным DockState.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub enum SurfaceKey {
    Main,
    Chat(u64),
    Player,
    Popup,
}

/// Компонент — единица содержимого в дереве узлов.
/// Заменяет плоский `Tab` enum из docked.rs.
///
/// Каждый компонент имеет TabId — уникальный идентификатор вкладки,
/// который используется как ключ в TabContextStore (пер-таб контекст).
/// TabId — u32 (как TenantId в lib_protocol), без аллокаций, Copy.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Component {
    pub id: TabId,
    pub kind: ComponentKind,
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
    /// Встроенный плеер — может жить внутри любого Container
    MediaPlayer {
        chat_id: Option<u64>,
    },
    /// Ссылка на вложенную поверхность (2-3 уровень вложенности)
    Surface(SurfaceKey),
}

impl Component {
    pub fn new(kind: ComponentKind) -> Self {
        Self {
            id: TabId::next(),
            kind,
        }
    }

    pub fn with_id(mut self, id: TabId) -> Self {
        self.id = id;
        self
    }

    pub fn from_screen(screen: &crate::voxy_ui::data_manager::AppScreen) -> Self {
        use crate::voxy_ui::data_manager::AppScreen;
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

    pub fn label(&self, dm: &crate::voxy_ui::data_manager::DataManager) -> String {
        match &self.kind {
            ComponentKind::Chats => "Чаты".into(),
            ComponentKind::ChatThread(id) => dm
                .chats
                .iter()
                .find(|c| c.id == *id)
                .map(|c| format!("Чат: {}", c.title))
                .unwrap_or_else(|| format!("Чат #{id}")),
            ComponentKind::Notifications => "Уведомления".into(),
            ComponentKind::Profile => "Профиль".into(),
            ComponentKind::GroupProfile(id) => dm
                .chats
                .iter()
                .find(|c| c.id == *id)
                .map(|c| format!("Группа: {}", c.title))
                .unwrap_or_else(|| "Профиль чата".into()),
            ComponentKind::Voice => {
                if dm.call.active {
                    format!("Звонок: {}", dm.call.peer_name)
                } else {
                    "Голос / Звонок".into()
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            ComponentKind::Camera => "Камера".into(),
            #[cfg(target_os = "linux")]
            ComponentKind::Screen => "Экран".into(),
            ComponentKind::UiKit => "Гайдлайн".into(),
            ComponentKind::MediaPlayer { .. } => "Плеер".into(),
            ComponentKind::Surface(key) => match key {
                SurfaceKey::Main => "Главная".into(),
                SurfaceKey::Chat(id) => format!("Поверхность чата #{id}"),
                SurfaceKey::Player => "Поверхность плеера".into(),
                SurfaceKey::Popup => "Попап".into(),
            },
        }
    }

    /// Может ли этот компонент быть контейнером для других?
    /// true = в него можно встроить вкладку (как Surface или split)
    pub fn is_embeddable(&self) -> bool {
        match &self.kind {
            // Контейнеры — в них можно встраивать
            ComponentKind::Chats => true,
            ComponentKind::ChatThread(_) => true,
            ComponentKind::Surface(_) => true,
            ComponentKind::Profile => true,
            ComponentKind::GroupProfile(_) => true,

            // Атомарные — в них встраивать нельзя, но их можно встроить в другое
            ComponentKind::Voice => false,
            #[cfg(not(target_arch = "wasm32"))]
            ComponentKind::Camera => false,
            #[cfg(target_os = "linux")]
            ComponentKind::Screen => false,
            ComponentKind::MediaPlayer { .. } => false,
            ComponentKind::Notifications => false,
            ComponentKind::UiKit => false,
        }
    }

    /// Можно ли этот компонент перетащить (встроить в другой)?
    pub fn is_draggable(&self) -> bool {
        !matches!(self.kind, ComponentKind::Surface(_))
    }

    /// Создать Surface-компонент, указывающий на вложенную поверхность
    pub fn surface(key: SurfaceKey) -> Self {
        Self::new(ComponentKind::Surface(key))
    }
}

/// Узел дерева — лист или контейнер.
///
/// В egui_dock 0.21 нет NodeDirection как публичного типа — направление
/// задаётся функцией split (split_right / split_down). Храним как bool.
#[derive(Clone, Debug)]
pub enum Node {
    Leaf {
        component: Component,
        ratio: f32,
    },
    Container {
        horizontal: bool,
        children: Vec<Node>,
        ratios: Vec<f32>,
    },
}

impl Node {
    pub fn leaf(component: Component) -> Self {
        Node::Leaf {
            component,
            ratio: 1.0,
        }
    }

    /// Разбить лист на контейнер + новый лист справа.
    pub fn split_right(self, ratio: f32, new_component: Component) -> Self {
        match self {
            Node::Leaf { component, .. } => Node::Container {
                horizontal: true,
                children: vec![Node::Leaf { component, ratio }, Node::leaf(new_component)],
                ratios: vec![ratio],
            },
            Node::Container { .. } => self,
        }
    }

    /// Найти компонент в дереве (рекурсивно, по TabId).
    pub fn find(&self, target: &Component) -> Option<usize> {
        match self {
            Node::Leaf { component, .. } => {
                if component.id == target.id {
                    Some(0)
                } else {
                    None
                }
            }
            Node::Container { children, .. } => {
                for (i, child) in children.iter().enumerate() {
                    if child.find(target).is_some() {
                        return Some(i);
                    }
                }
                None
            }
        }
    }

    /// Удалить компонент из дерева. Возвращает true, если найден и удалён.
    pub fn remove(&mut self, target: &Component) -> bool {
        match self {
            Node::Leaf { component, .. } => component.id == target.id,
            Node::Container { children, .. } => {
                if let Some(pos) = children.iter().position(|c| c.find(target).is_some()) {
                    children.remove(pos);
                    true
                } else {
                    false
                }
            }
        }
    }
}
