//! Рекурсивное дерево узлов — замена egui_dock::DockState.
//!
//! Дерево не зависит от egui_dock вообще. Рендеринг — в area.rs.

use super::node::{Component, ComponentKind, DisplayMode};

/// Узел дерева.
#[derive(Clone, Debug)]
pub enum Node {
    /// Лист — один компонент.
    Leaf {
        component: Component,
        /// Относительная ширина/высота (0.0..1.0) внутри родителя.
        ratio: f32,
    },
    /// Горизонтальный или вертикальный сплит.
    Split {
        horizontal: bool,
        children: Vec<Node>,
        /// Соотношения между детьми (len = children.len() - 1).
        ratios: Vec<f32>,
    },
    /// Стек вкладок (как TabBar).
    Stack {
        children: Vec<Component>,
        active: usize,
        /// Относительный размер внутри родителя.
        ratio: f32,
    },
}

impl Node {
    pub fn leaf(mut component: Component) -> Self {
        component.display = DisplayMode::Embedded;
        Node::Leaf {
            component,
            ratio: 1.0,
        }
    }

    /// Привести `display` к структуре дерева и схлопнуть Stack из одной вкладки:
    /// Leaf → `Embedded` (тонкая шапка-ручка), дети Stack → `Page` (вкладки).
    pub fn normalize_display(&mut self) {
        if let Node::Stack { children, .. } = self {
            if children.len() == 1 {
                if let Some(only) = children.pop() {
                    *self = Node::leaf(only);
                }
            }
        }
        match self {
            Node::Leaf { component, .. } => component.display = DisplayMode::Embedded,
            Node::Split { children, .. } => {
                for child in children.iter_mut() {
                    child.normalize_display();
                }
            }
            Node::Stack { children, .. } => {
                for child in children.iter_mut() {
                    child.display = DisplayMode::Page;
                }
            }
        }
    }

    pub fn stack(components: Vec<Component>) -> Self {
        Node::Stack {
            active: 0,
            children: components,
            ratio: 1.0,
        }
    }

    /// Разбить узел: добавить `new_component` как панель справа (горизонтальный Split).
    /// Leaf → Split [existing, new]; Stack → Split [Stack, new];
    /// Split → добавить нового ребёнка справа (соотношения пополам).
    pub fn split_right(self, ratio: f32, new_component: Component) -> Self {
        let new_leaf = Node::leaf(new_component);
        match self {
            Node::Leaf { component, .. } => Node::Split {
                horizontal: true,
                children: vec![
                    Node::Leaf { component, ratio: 1.0 - ratio },
                    new_leaf,
                ],
                ratios: vec![ratio],
            },
            Node::Stack { .. } => Node::Split {
                horizontal: true,
                children: vec![self, new_leaf],
                ratios: vec![ratio],
            },
            Node::Split { horizontal, mut children, mut ratios } => {
                if horizontal {
                    children.push(new_leaf);
                    let n = children.len();
                    ratios = if n > 1 {
                        vec![1.0 / n as f32; n - 1]
                    } else {
                        Vec::new()
                    };
                    Node::Split { horizontal, children, ratios }
                } else {
                    Node::Split {
                        horizontal: true,
                        children: vec![Node::Split { horizontal, children, ratios }, new_leaf],
                        ratios: vec![1.0 - ratio],
                    }
                }
            }
        }
    }

    /// Найти компонент по kind (рекурсивно).
    pub fn find_kind(&self, kind: &ComponentKind) -> Option<&Component> {
        match self {
            Node::Leaf { component, .. } => {
                if component.kind == *kind {
                    Some(component)
                } else {
                    None
                }
            }
            Node::Split { children, .. } => {
                for child in children {
                    if let Some(found) = child.find_kind(kind) {
                        return Some(found);
                    }
                }
                None
            }
            Node::Stack { children, .. } => {
                for child in children {
                    if child.kind == *kind {
                        return Some(child);
                    }
                }
                None
            }
        }
    }

    /// Удалить компонент по kind. Возвращает true если найден и удалён.
    pub fn remove_kind(&mut self, kind: &ComponentKind) -> bool {
        match self {
            Node::Leaf { component, .. } => {
                if component.kind == *kind {
                    true
                } else {
                    false
                }
            }
            Node::Split { children, .. } => {
                let mut removed = false;
                for child in children.iter_mut() {
                    if child.remove_kind(kind) {
                        removed = true;
                    }
                }
                // Если все дети удалены — схлопнуть в пустой Leaf
                if children.is_empty() {
                    // не можем изменить self здесь, вернём true
                }
                removed
            }
            Node::Stack { children, active, .. } => {
                let before = children.len();
                children.retain(|c| c.kind != *kind);
                if children.len() != before {
                    *active = (*active).min(children.len().saturating_sub(1));
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Рекурсивно найти компонент по TabId.
    pub fn find_component_by_id(&self, id: crate::voxy_ui::dock::context::TabId) -> Option<Component> {
        match self {
            Node::Leaf { component, .. } => {
                if component.id == id { Some(component.clone()) } else { None }
            }
            Node::Split { children, .. } => {
                for child in children {
                    if let Some(found) = child.find_component_by_id(id) {
                        return Some(found);
                    }
                }
                None
            }
            Node::Stack { children, .. } => {
                for child in children {
                    if child.id == id {
                        return Some(child.clone());
                    }
                }
                // Рекурсивно — на случай вложенных Stack (не бывает, но безопасно)
                None
            }
        }
    }

    /// Рекурсивно обойти все листья.
    pub fn for_each_leaf<F>(&self, f: &mut F)
    where
        F: FnMut(&Component),
    {
        match self {
            Node::Leaf { component, .. } => f(component),
            Node::Split { children, .. } => {
                for child in children {
                    child.for_each_leaf(f);
                }
            }
            Node::Stack { children, .. } => {
                for child in children {
                    f(child);
                }
            }
        }
    }

    /// Первый встреченный Leaf-компонент (для drop-зоны Split).
    pub fn first_leaf(&self) -> Option<Component> {
        match self {
            Node::Leaf { component, .. } => Some(component.clone()),
            Node::Split { children, .. } => children.iter().find_map(|c| c.first_leaf()),
            Node::Stack { children, .. } => children.first().cloned(),
        }
    }

    /// Есть ли в этом поддереве хотя бы один embeddable компонент.
    pub fn has_embeddable(&self) -> bool {
        match self {
            Node::Leaf { component, .. } => component.is_embeddable(),
            Node::Split { children, .. } => children.iter().any(|c| c.has_embeddable()),
            Node::Stack { children, .. } => children.iter().any(|c| c.is_embeddable()),
        }
    }

    /// Количество вкладок в Stack (0 если не Stack).
    pub fn stack_len(&self) -> usize {
        match self {
            Node::Stack { children, .. } => children.len(),
            _ => 0,
        }
    }

    /// Удалить компонент по TabId (рекурсивно). Возвращает true если найден и удалён.
    pub fn remove_by_id(&mut self, id: crate::voxy_ui::dock::context::TabId) -> bool {
        match self {
            Node::Leaf { component, .. } => component.id == id,
            Node::Split { children, .. } => {
                // Рекурсивно удалить из детей; если ребёнок-лист совпал — удалить сам ребёнок
                let mut removed = false;
                children.retain(|child| {
                    if child.contains_id(id) {
                        // Этот ребёнок (или его поддерево) содержит id.
                        // Если ребёнок сам Leaf с этим id — удаляем целиком (не retain).
                        // Если Split/Stack — мутировать нельзя в retain, пропустим и обработаем ниже.
                        if matches!(child, Node::Leaf { .. }) {
                            removed = true;
                            false // удаляем этот элемент из vec
                        } else {
                            true // обработаем отдельным проходом
                        }
                    } else {
                        true
                    }
                });
                // Отдельный проход для вложенных Split/Stack
                for child in children.iter_mut() {
                    if child.remove_by_id(id) {
                        removed = true;
                    }
                }
                removed
            }
            Node::Stack { children, active, .. } => {
                let before = children.len();
                children.retain(|c| c.id != id);
                if children.len() != before {
                    *active = (*active).min(children.len().saturating_sub(1));
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Схлопнуть пустые Stack/Split и Split с единственным ребёнком (как в egui_dock).
    pub fn simplify(self) -> Option<Node> {
        match self {
            Node::Leaf { .. } => Some(self),
            Node::Stack { mut children, active, ratio } => match children.len() {
                0 => None,
                // Одна вкладка — шапка-таббар не нужна: превращаем в встроенный блок.
                1 => children.pop().map(Node::leaf),
                n => Some(Node::Stack { children, active: active.min(n - 1), ratio }),
            },
            Node::Split { horizontal, children, mut ratios } => {
                let mut kept: Vec<Node> = children.into_iter().filter_map(Node::simplify).collect();
                match kept.len() {
                    0 => None,
                    1 => kept.into_iter().next(),
                    n => {
                        if ratios.len() != n - 1 {
                            ratios = vec![1.0 / n as f32; n - 1];
                        }
                        Some(Node::Split {
                            horizontal,
                            children: kept,
                            ratios,
                        })
                    }
                }
            }
        }
    }

    /// Активировать вкладку по ComponentKind, если она находится внутри Stack.
    pub fn activate_kind(&mut self, kind: &ComponentKind) -> bool {
        match self {
            Node::Leaf { component, .. } => component.kind == *kind,
            Node::Split { children, .. } => {
                for child in children.iter_mut() {
                    if child.activate_kind(kind) {
                        return true;
                    }
                }
                false
            }
            Node::Stack { children, active, .. } => {
                if let Some(pos) = children.iter().position(|c| c.kind == *kind) {
                    *active = pos;
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Есть ли в этом поддереве компонент с данным TabId.
    pub fn contains_id(&self, id: crate::voxy_ui::dock::context::TabId) -> bool {
        match self {
            Node::Leaf { component, .. } => component.id == id,
            Node::Split { children, .. } => children.iter().any(|c| c.contains_id(id)),
            Node::Stack { children, .. } => children.iter().any(|c| c.id == id),
        }
    }

    /// Грубый hit-test: содержит ли этот узел точку (для drop-зоны Split).
    /// Без геометрии — просто проверяет что узел не пуст.
    pub fn contains_pointer(&self, _pointer: egui::Pos2) -> bool {
        match self {
            Node::Leaf { .. } => true,
            Node::Split { children, .. } => children.iter().any(|c| c.contains_pointer(_pointer)),
            Node::Stack { children, .. } => !children.is_empty(),
        }
    }

    /// Рекурсивно найти узел по TabId (immutable).
    pub fn find_node_by_id(&self, id: crate::voxy_ui::dock::context::TabId) -> Option<&Node> {
        if self.id() == id {
            return Some(self);
        }
        match self {
            Node::Leaf { .. } => None,
            Node::Split { children, .. } => children.iter().find_map(|c| c.find_node_by_id(id)),
            Node::Stack { children, .. } => {
                if children.iter().any(|c| c.id == id) {
                    Some(self)
                } else {
                    None
                }
            }
        }
    }

    /// Рекурсивно найти узел по TabId (mutable).
    pub fn find_node_by_id_mut(&mut self, id: crate::voxy_ui::dock::context::TabId) -> Option<&mut Node> {
        if self.id() == id {
            return Some(self);
        }
        match self {
            Node::Leaf { .. } => None,
            Node::Split { children, .. } => children.iter_mut().find_map(|c| c.find_node_by_id_mut(id)),
            Node::Stack { children, .. } => {
                if children.iter().any(|c| c.id == id) {
                    Some(self)
                } else {
                    None
                }
            }
        }
    }

    /// TabId самого узла (Leaf: id компонента; Stack: id активной вкладки; Split: id первого листа).
    pub fn id(&self) -> crate::voxy_ui::dock::context::TabId {
        match self {
            Node::Leaf { component, .. } => component.id,
            Node::Split { children, .. } => children.first().map(|c| c.id()).unwrap_or(crate::voxy_ui::dock::context::TabId::NONE),
            Node::Stack { children, active, .. } => children.get(*active).map(|c| c.id).unwrap_or(crate::voxy_ui::dock::context::TabId::NONE),
        }
    }

    /// Дети Split-узла (если это Split).
    pub fn children(&self) -> Option<&[Node]> {
        match self {
            Node::Split { children, .. } => Some(children),
            _ => None,
        }
    }

    /// Дети Split-узла (mutable, если это Split).
    pub fn children_mut(&mut self) -> Option<&mut Vec<Node>> {
        match self {
            Node::Split { children, .. } => Some(children),
            _ => None,
        }
    }

    /// Ориентация Split-узла (если это Split).
    pub fn is_horizontal(&self) -> Option<bool> {
        match self {
            Node::Split { horizontal, .. } => Some(*horizontal),
            _ => None,
        }
    }

    /// Соотношения Split-узла (если это Split).
    pub fn ratios(&self) -> Option<&[f32]> {
        match self {
            Node::Split { ratios, .. } => Some(ratios),
            _ => None,
        }
    }

    /// Установить активную вкладку Stack-узла.
    pub fn set_active(&mut self, idx: usize) {
        if let Node::Stack { active, children, .. } = self {
            *active = idx.min(children.len().saturating_sub(1));
        }
    }

    /// Рекурсивно вставить `dragged` рядом с узлом `target_id`.
    /// Возвращает `Some(replacement)` если этот узел должен быть заменён
    /// (Leaf → Split/Stack; Stack при non-Center edge → Split [Stack, new Leaf]).
    /// Center → push в Stack (in-place, возвращает None).
    pub fn insert_near(
        &mut self,
        target_id: crate::voxy_ui::dock::context::TabId,
        mut dragged: Component,
        edge: super::area::DropEdge,
    ) -> Option<Node> {
        use super::area::DropEdge;
        match self {
            // --- Лист: цель найдена, превратить по edge ---
            Node::Leaf { component, .. } if component.id == target_id => {
                let existing = component.clone();
                let replacement = match edge {
                    DropEdge::Center => Node::Stack {
                        children: vec![existing, dragged],
                        active: 1,
                        ratio: 1.0,
                    },
                    DropEdge::Left | DropEdge::Top => Node::Split {
                        horizontal: matches!(edge, DropEdge::Left),
                        children: vec![Node::leaf(dragged), Node::Leaf { component: existing, ratio: 1.0 }],
                        ratios: vec![0.5],
                    },
                    DropEdge::Right | DropEdge::Bottom => Node::Split {
                        horizontal: matches!(edge, DropEdge::Right),
                        children: vec![Node::Leaf { component: existing, ratio: 1.0 }, Node::leaf(dragged)],
                        ratios: vec![0.5],
                    },
                };
                Some(replacement)
            }
            Node::Leaf { .. } => None,

            // --- Split: рекурсия; если ребёнок вернулся как Some — заменить ---
            Node::Split { children, .. } => {
                for child in children.iter_mut() {
                    if let Some(repl) = child.insert_near(target_id, dragged.clone(), edge) {
                        *child = repl;
                        return None; // замена произошла внутри, self не меняется
                    }
                }
                None
            }

            // --- Stack: ребёнок-цель найден ---
            Node::Stack { children, active, .. } => {
                if children.iter().any(|c| c.id == target_id) {
                    match edge {
                        // Center → вкладка in-place
                        DropEdge::Center => {
                            if let Some(pos) = children.iter().position(|c| c.id == dragged.id || c.kind == dragged.kind) {
                                *active = pos;
                            } else {
                                children.push(dragged);
                                *active = children.len() - 1;
                            }
                            None
                        }
                        // non-Center → обернуть ЭТОТ Stack в Split [Stack, dragged] (или [dragged, Stack])
                        _ => {
                            // На случай прямого вызова insert_near без move_near: убираем дубликат dragged,
                            // но НЕ трогаем target_id!
                            children.retain(|c| c.id != dragged.id);
                            if children.is_empty() {
                                return None;
                            }
                            *active = (*active).min(children.len().saturating_sub(1));
                            let stack_clone = self.clone();
                            let dragged_leaf = Node::leaf(dragged);
                            let replacement = match edge {
                                DropEdge::Left | DropEdge::Top => Node::Split {
                                    horizontal: matches!(edge, DropEdge::Left),
                                    children: vec![dragged_leaf, stack_clone],
                                    ratios: vec![0.5],
                                },
                                DropEdge::Right | DropEdge::Bottom => Node::Split {
                                    horizontal: matches!(edge, DropEdge::Right),
                                    children: vec![stack_clone, dragged_leaf],
                                    ratios: vec![0.5],
                                },
                                DropEdge::Center => unreachable!(),
                            };
                            Some(replacement)
                        }
                    }
                } else {
                    None
                }
            }
        }
    }
}

/// Корень дерева — обёртка над Node с поддержкой нескольких поверхностей.

/// Корень дерева — обёртка над Node с поддержкой нескольких поверхностей.

/// Корень дерева — обёртка над Node с поддержкой нескольких поверхностей.
#[derive(Clone, Debug)]
pub struct DockTree {
    pub main: Node,
    /// Вложенные поверхности (ключ → корень дерева поверхности).
    pub surfaces: std::collections::HashMap<String, Node>,
    pub active_surface: Option<String>,
}

impl DockTree {
    pub fn new(initial: Vec<Component>) -> Self {
        let main = if initial.len() == 1 {
            Node::leaf(initial.into_iter().next().unwrap())
        } else {
            Node::stack(initial)
        };
        Self {
            main,
            surfaces: Default::default(),
            active_surface: None,
        }
    }

    pub fn surface_mut(&mut self, key: String) -> &mut Node {
        self.surfaces.entry(key.clone()).or_insert_with(|| {
            Node::leaf(Component::new(ComponentKind::Container {
                title: key.clone(),
            }))
        })
    }

    pub fn push_to_main(&mut self, comp: Component) {
        match &mut self.main {
            Node::Leaf { .. } => {
                // Превратить лист в Stack
                let existing = match self.main.clone() {
                    Node::Leaf { component, .. } => component,
                    _ => unreachable!(),
                };
                self.main = Node::Stack {
                    children: vec![existing, comp],
                    active: 1,
                    ratio: 1.0,
                };
            }
            Node::Stack { children, active, .. } => {
                if !children.iter().any(|c| c.kind == comp.kind) {
                    children.push(comp);
                    *active = children.len() - 1;
                } else {
                    *active = children.iter().position(|c| c.kind == comp.kind).unwrap_or(0);
                }
            }
            Node::Split { .. } => {
                // В Split нельзя push — создаём Stack рядом
            }
        }
    }

    /// Показать компонент отдельной панелью-сплитом справа.
    /// Если такой kind уже открыт — просто активировать его вкладку.
    pub fn open_as_split(&mut self, ratio: f32, comp: Component) {
        if self.find_kind(&comp.kind).is_some() {
            self.activate_kind(&comp.kind);
        } else {
            self.split_main_right(ratio, comp);
        }
    }

    pub fn split_main_right(&mut self, ratio: f32, comp: Component) {
        self.main = self.main.clone().split_right(ratio, comp);
    }

    /// Добавить компонент в main: если Leaf → превратить в Stack,
    /// если Stack → push (с дедупликацией), если Split → заменить первый Leaf на Stack.
    pub fn add_to_main(&mut self, comp: Component) {
        // Дедупликация по kind — если уже есть такой компонент, просто активируем
        if let Some(existing) = self.find_kind(&comp.kind) {
            // Найти и активировать (упрощённо: для Stack — сдвинуть active)
            if let Node::Stack { children, active, .. } = &mut self.main {
                if let Some(pos) = children.iter().position(|c| c.kind == comp.kind) {
                    *active = pos;
                }
            }
            return;
        }
        match &mut self.main {
            Node::Leaf { .. } => {
                let existing = match self.main.clone() {
                    Node::Leaf { component, .. } => component,
                    _ => unreachable!(),
                };
                self.main = Node::Stack {
                    children: vec![existing, comp],
                    active: 1,
                    ratio: 1.0,
                };
            }
            Node::Stack { children, active, .. } => {
                if !children.iter().any(|c| c.kind == comp.kind) {
                    children.push(comp);
                    *active = children.len() - 1;
                } else {
                    *active = children.iter().position(|c| c.kind == comp.kind).unwrap_or(0);
                }
            }
            Node::Split { children, .. } => {
                // Найти первый Leaf в Split и превратить в Stack
                for child in children.iter_mut() {
                    if let Node::Leaf { component: existing, .. } = child {
                        let existing_clone = existing.clone();
                        *child = Node::Stack {
                            children: vec![existing_clone, comp],
                            active: 1,
                            ratio: 1.0,
                        };
                        return;
                    }
                }
                // Нет Leaf — добавить как новый Leaf в Split (упрощённо)
                // (в реальном приложении — рекурсивный поиск)
            }
        }
    }

    pub fn find_kind(&self, kind: &ComponentKind) -> Option<&Component> {
        self.main.find_kind(kind)
    }

    pub fn remove_kind(&mut self, kind: &ComponentKind) {
        let mut ids = Vec::new();
        self.main.for_each_leaf(&mut |c| {
            if c.kind == *kind {
                ids.push(c.id);
            }
        });
        for id in ids {
            self.remove_by_id(id);
        }
    }

    /// Есть ли в main-дереве embeddable компонент (для решения: split или push).
    pub fn main_has_embeddable(&self) -> bool {
        self.main.has_embeddable()
    }

    /// Вставить `dragged` рядом с компонентом `target_id` в main-дереве.
    /// Возвращает true если вставлено успешно.
    /// НЕ удаляет исходник — удаление должен сделать вызывающий код.
    pub fn insert_near(&mut self, target_id: crate::voxy_ui::dock::context::TabId, dragged: Component, edge: super::area::DropEdge) -> bool {
        let dragged_id = dragged.id;
        if let Some(repl) = self.main.insert_near(target_id, dragged, edge) {
            self.main = repl;
            true
        } else {
            self.main.contains_id(dragged_id)
        }
    }

    /// Переместить `dragged` рядом с `target_id` (move, не copy), как в egui_dock:
    /// сначала удалить `dragged` из старого места и схлопнуть пустые узлы,
    /// затем вставить `dragged` рядом с `target_id`.
    pub fn move_near(&mut self, target_id: crate::voxy_ui::dock::context::TabId, dragged: Component, edge: super::area::DropEdge) -> bool {
        if target_id == dragged.id || !self.main.contains_id(target_id) {
            return false;
        }
        let dragged_id = dragged.id;
        self.remove_by_id(dragged_id);
        if let Some(repl) = self.main.insert_near(target_id, dragged, edge) {
            self.main = repl;
            true
        } else {
            self.main.contains_id(dragged_id)
        }
    }

    pub fn activate_kind(&mut self, kind: &ComponentKind) -> bool {
        self.main.activate_kind(kind)
    }

    /// Найти узел по TabId (рекурсивно).
    pub fn find_node_by_id(&mut self, id: crate::voxy_ui::dock::context::TabId) -> Option<&mut Node> {
        self.main.find_node_by_id_mut(id)
    }

    /// Удалить компонент по TabId (рекурсивно) и схлопнуть пустые контейнеры.
    pub fn remove_by_id(&mut self, id: crate::voxy_ui::dock::context::TabId) -> bool {
        let removed = self.main.remove_by_id(id);
        if removed {
            let placeholder = Node::leaf(Component::new(ComponentKind::Container {
                title: "empty".into(),
            }));
            let old = std::mem::replace(&mut self.main, placeholder);
            if let Some(simplified) = old.simplify() {
                self.main = simplified;
            }
        }
        removed
    }
}
