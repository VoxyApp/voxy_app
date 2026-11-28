use rustc_hash::FxHashMap;

use egui::Sense;

use super::context::{TabContext, TabContextStore, TabId};
use super::dock2::node::{Component, ComponentKind, SurfaceKey};
use super::dock2::drag::DragState;
use super::dock2::tree::DockTree;

/// Событие, которое один компонент может отправить другому.
#[derive(Clone, Debug, PartialEq)]
pub enum TabEvent {
    FileDrop {
        source: TabId,
        target: TabId,
        file_id: u64,
    },
    ComponentMove {
        source: TabId,
        target: SurfaceKey,
    },
    Embed {
        source: TabId,
        target: TabId,
    },
    SplitNext {
        source: TabId,
        ratio: f32,
    },
    Custom {
        kind: u32,
        payload: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EventKind(u32);

impl EventKind {
    pub fn register(name: &str) -> Self {
        let mut hash: u32 = 0x811c_9dc5;
        for byte in name.bytes() {
            hash = hash.wrapping_mul(0x0100_0193) ^ (byte as u32);
        }
        Self(hash)
    }

    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Debug)]
pub enum TabAction {
    None,
    MoveToSurface {
        source: TabId,
        target: SurfaceKey,
    },
    SplitRight {
        source: TabId,
        target: SurfaceKey,
        ratio: f32,
    },
    EmbedAsSurface {
        source: TabId,
        target: TabId,
    },
    Close(TabId),
}

pub struct TabManager {
    pub dock: DockTree,
    pub drag: DragState,
    events: Vec<Option<TabEvent>>,
    event_count: usize,
    event_kinds: FxHashMap<u32, &'static str>,
    contexts: TabContextStore,
}

impl TabManager {
    pub fn new(initial: Vec<Component>) -> Self {
        Self {
            dock: DockTree::new(initial),
            drag: DragState::default(),
            events: Default::default(),
            event_count: 0,
            event_kinds: FxHashMap::default(),
            contexts: TabContextStore::default(),
        }
    }

    pub fn push_event(&mut self, event: TabEvent) {
        if self.event_count < 16 {
            self.events.push(Some(event));
            self.event_count += 1;
        }
    }

    pub fn process_events(&mut self) -> Vec<TabAction> {
        let mut actions = Vec::with_capacity(self.event_count);
        for i in 0..self.event_count {
            if let Some(event) = self.events[i].take() {
                if let Some(action) = self.resolve_one(event) {
                    actions.push(action);
                }
            }
        }
        self.event_count = 0;
        self.events.clear();
        actions
    }

    pub fn apply_actions(&mut self, actions: Vec<TabAction>) {
        for action in actions {
            match action {
                TabAction::None => {}
                TabAction::MoveToSurface { source, target } => {
                    if let Some(comp) = self.find_component_by_id(source) {
                        self.dock.remove_kind(&comp.kind);
                        self.dock.add_to_main(comp);
                    }
                }
                TabAction::SplitRight { source, target: _, ratio } => {
                    if let Some(comp) = self.find_component_by_id(source) {
                        self.dock.add_to_main(comp);
                    }
                }
                TabAction::EmbedAsSurface { source, target } => {
                    if let Some(target_comp) = self.find_component_by_id(target) {
                        if target_comp.is_embeddable() {
                            let surface_comp = Component::new(ComponentKind::Container {
                                title: format!("Surface_{}", source.as_u32()),
                            });
                            self.dock.add_to_main(surface_comp);
                        }
                    }
                }
                TabAction::Close(id) => {
                    if let Some(comp) = self.find_component_by_id(id) {
                        self.dock.remove_kind(&comp.kind);
                    }
                }
            }
        }
    }

    pub fn start_drag(&mut self, comp: Component, _from_surface: SurfaceKey) {
        self.drag.start_detached(comp);
    }

    pub fn can_drop_on(&self, target: &Component) -> bool {
        self.drag.dragged.is_some() && target.is_embeddable()
    }

    pub fn finish_drag(&mut self, target: Component, _target_surface: SurfaceKey) {
        if let Some(dragged) = self.drag.dragged.take() {
            if target.is_embeddable() {
                self.push_event(TabEvent::Embed {
                    source: dragged.id,
                    target: target.id,
                });
            } else {
                self.push_event(TabEvent::SplitNext {
                    source: dragged.id,
                    ratio: 0.5,
                });
            }
        }
        self.drag.cancel();
    }

    fn resolve_one(&mut self, event: TabEvent) -> Option<TabAction> {
        match &event {
            TabEvent::FileDrop { source, target, file_id } => {
                let _ = (source, target, file_id);
                Some(TabAction::None)
            }
            TabEvent::ComponentMove { source, target } => {
                Some(TabAction::MoveToSurface {
                    source: *source,
                    target: target.clone(),
                })
            }
            TabEvent::Embed { source, target } => {
                Some(TabAction::EmbedAsSurface {
                    source: *source,
                    target: *target,
                })
            }
            TabEvent::SplitNext { source, ratio } => {
                Some(TabAction::SplitRight {
                    source: *source,
                    target: SurfaceKey::Main,
                    ratio: *ratio,
                })
            }
            TabEvent::Custom { kind, payload } => {
                let _ = (kind, payload);
                Some(TabAction::None)
            }
        }
    }

    pub fn context_mut(&mut self, id: TabId) -> &mut TabContext {
        self.contexts.get_or_create(id)
    }

    pub fn context(&self, id: TabId) -> Option<&TabContext> {
        self.contexts.get(id)
    }

    fn find_component_by_id(&mut self, id: TabId) -> Option<Component> {
        let _ = id;
        None
    }

    pub fn register_event_kind(&mut self, name: &'static str) -> EventKind {
        let kind = EventKind::register(name);
        self.event_kinds.insert(kind.as_u32(), name);
        kind
    }
}
