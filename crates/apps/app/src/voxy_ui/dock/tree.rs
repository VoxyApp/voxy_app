//! Заглушка — старая реализация DockState на egui_dock.
//! Реальная логика теперь в dock2::tree::DockTree.
//! Этот файл оставлен для обратной совместимости ссылок.

use rustc_hash::FxHashMap;

use super::context::{TabContext, TabContextStore, TabId};
use super::node::{Component, ComponentKind, SurfaceKey};

/// Устаревшая обёртка — не используется в новом коде.
/// Сохранена чтобы не ломать внешние ссылки.
#[derive(Clone, Debug)]
pub struct DockState {
    pub main: Vec<Component>,
    pub surfaces: FxHashMap<SurfaceKey, Vec<Component>>,
    pub active: SurfaceKey,
    pub contexts: TabContextStore,
}

impl DockState {
    pub fn new(initial: Vec<Component>) -> Self {
        Self {
            main: initial,
            surfaces: FxHashMap::default(),
            active: SurfaceKey::Main,
            contexts: TabContextStore::default(),
        }
    }

    pub fn surface_mut(&mut self, key: SurfaceKey) -> &mut Vec<Component> {
        self.surfaces.entry(key.clone()).or_insert_with(|| {
            let comp = match &key {
                SurfaceKey::Chat(id) => Component::new(ComponentKind::ChatThread(*id)),
                SurfaceKey::Player => Component::new(ComponentKind::MediaPlayer { chat_id: None }),
                SurfaceKey::Popup => Component::new(ComponentKind::Notifications),
                SurfaceKey::Main => Component::new(ComponentKind::Chats),
            };
            vec![comp]
        })
    }

    pub fn main_surface_mut(&mut self) -> &mut Vec<Component> {
        &mut self.main
    }

    pub fn activate_or_push(&mut self, _key: SurfaceKey, comp: Component) {
        if !self.main.iter().any(|c| c.kind == comp.kind) {
            self.main.push(comp);
        }
    }

    pub fn split_surface_right(&mut self, _key: SurfaceKey, _ratio: f32, comp: Component) {
        self.main.push(comp);
    }

    pub fn find_anywhere_kind(&mut self, kind: &ComponentKind) -> Option<(SurfaceKey, usize)> {
        if let Some(pos) = self.main.iter().position(|c| c.kind == *kind) {
            return Some((SurfaceKey::Main, pos));
        }
        for (k, surf) in &self.surfaces {
            if let Some(pos) = surf.iter().position(|c| c.kind == *kind) {
                return Some((k.clone(), pos));
            }
        }
        None
    }

    pub fn find_anywhere(&mut self, comp: &Component) -> Option<usize> {
        self.main.iter().position(|c| c.id == comp.id)
    }

    pub fn remove_all(&mut self, key: SurfaceKey, comp: &Component) {
        if let Some(surf) = self.surfaces.get_mut(&key) {
            surf.retain(|c| c.id != comp.id);
        }
        if key != SurfaceKey::Main {
            self.main.retain(|c| c.id != comp.id);
        }
    }

    pub fn move_component(&mut self, _from: SurfaceKey, _to: SurfaceKey, _comp: Component) {
        // заглушка
    }

    pub fn context_mut(&mut self, id: TabId) -> &mut TabContext {
        self.contexts.get_or_create(id)
    }
}
