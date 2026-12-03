//! Чистое рекурсивное дерево узлов (`Leaf` / `Split` / `Stack`) без зависимости от egui.

use crate::ComponentRef;
use crate::ids::{Component, ComponentId};
use crate::payload::Edge;

/// Минимальная доля стороны для дочернего узла при сплите или ресайзе.
pub const MIN_RATIO: f32 = 0.08;

/// Область действия операции относительно узла.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Scope {
    /// Конкретная панель (`Leaf` или `Stack`), содержащая компонент.
    Panel,
    /// Поддерево (например, группа сплитов), начинающееся с указанного узла.
    Subtree,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Leaf(Component),
    Split {
        horizontal: bool,
        children: Vec<Node>,
        /// Доли первых `n - 1` детей (`ratios.len() == children.len() - 1`).
        ratios: Vec<f32>,
    },
    Stack {
        children: Vec<Component>,
        active: usize,
    },
}

/// Доли всех `n` детей по массиву `ratios` длины `n - 1` (последний получает остаток).
pub fn shares(ratios: &[f32], n: usize) -> Vec<f32> {
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![1.0];
    }
    let mut out = Vec::with_capacity(n);
    let mut used = 0.0_f32;
    for i in 0..n {
        let s = if i < n - 1 {
            let r = ratios.get(i).copied().unwrap_or(1.0 / n as f32);
            let clamped = r.clamp(MIN_RATIO, (1.0 - used - MIN_RATIO).max(MIN_RATIO));
            used += clamped;
            clamped
        } else {
            (1.0 - used).max(MIN_RATIO)
        };
        out.push(s);
    }
    let sum: f32 = out.iter().sum();
    if sum > 0.0 {
        for x in &mut out {
            *x /= sum;
        }
    }
    out
}

/// Обратное преобразование: из долей `n` детей получить `ratios` длины `n - 1`.
pub fn ratios_from_shares(s: &[f32]) -> Vec<f32> {
    if s.len() <= 1 {
        return Vec::new();
    }
    s[..s.len() - 1].to_vec()
}

impl Node {
    pub fn empty() -> Self {
        Node::Stack {
            children: Vec::new(),
            active: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Node::Leaf(_) => false,
            Node::Split { children, .. } => children.is_empty(),
            Node::Stack { children, .. } => children.is_empty(),
        }
    }

    pub fn contains(&self, id: ComponentId) -> bool {
        match self {
            Node::Leaf(c) => c.id == id,
            Node::Split { children, .. } => children.iter().any(|c| c.contains(id)),
            Node::Stack { children, .. } => children.iter().any(|c| c.id == id),
        }
    }

    pub fn get(&self, id: ComponentId) -> Option<Component> {
        match self {
            Node::Leaf(c) => (c.id == id).then_some(*c),
            Node::Split { children, .. } => children.iter().find_map(|c| c.get(id)),
            Node::Stack { children, .. } => children.iter().find(|c| c.id == id).copied(),
        }
    }

    pub fn find_ref(&self, r: ComponentRef) -> Option<Component> {
        match self {
            Node::Leaf(c) => (c.r#ref == r).then_some(*c),
            Node::Split { children, .. } => children.iter().find_map(|c| c.find_ref(r)),
            Node::Stack { children, .. } => children.iter().find(|c| c.r#ref == r).copied(),
        }
    }

    pub fn collect_components(&self, out: &mut Vec<Component>) {
        match self {
            Node::Leaf(c) => out.push(*c),
            Node::Split { children, .. } => {
                for ch in children {
                    ch.collect_components(out);
                }
            }
            Node::Stack { children, .. } => out.extend_from_slice(children),
        }
    }

    /// Все компоненты той же панели (`Leaf` -> сам компонент, `Stack` -> все вкладки стека, если `id` в нём).
    pub fn panel_members(&self, id: ComponentId) -> Vec<ComponentId> {
        match self {
            Node::Leaf(c) if c.id == id => vec![c.id],
            Node::Leaf(_) => Vec::new(),
            Node::Stack { children, .. } if children.iter().any(|c| c.id == id) => {
                children.iter().map(|c| c.id).collect()
            }
            Node::Stack { .. } => Vec::new(),
            Node::Split { children, .. } => {
                for ch in children {
                    let members = ch.panel_members(id);
                    if !members.is_empty() {
                        return members;
                    }
                }
                Vec::new()
            }
        }
    }

    pub fn first_component(&self) -> Option<Component> {
        match self {
            Node::Leaf(c) => Some(*c),
            Node::Stack { children, .. } => children.first().copied(),
            Node::Split { children, .. } => children.iter().find_map(Node::first_component),
        }
    }

    pub fn activate(&mut self, id: ComponentId) -> bool {
        match self {
            Node::Leaf(c) => c.id == id,
            Node::Split { children, .. } => children.iter_mut().any(|c| c.activate(id)),
            Node::Stack { children, active } => {
                if let Some(pos) = children.iter().position(|c| c.id == id) {
                    *active = pos;
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn path_to_panel(&self, id: ComponentId, path: &mut Vec<usize>) -> bool {
        match self {
            Node::Leaf(c) => c.id == id,
            Node::Stack { children, .. } => children.iter().any(|c| c.id == id),
            Node::Split { children, .. } => {
                for (i, ch) in children.iter().enumerate() {
                    path.push(i);
                    if ch.path_to_panel(id, path) {
                        return true;
                    }
                    path.pop();
                }
                false
            }
        }
    }

    pub fn at_mut(&mut self, path: &[usize]) -> Option<&mut Node> {
        let mut cur = self;
        for &idx in path {
            match cur {
                Node::Split { children, .. } => cur = children.get_mut(idx)?,
                _ => return None,
            }
        }
        Some(cur)
    }

    pub fn remove(&mut self, id: ComponentId) -> bool {
        match self {
            Node::Leaf(c) => {
                if c.id == id {
                    *self = Node::empty();
                    true
                } else {
                    false
                }
            }
            Node::Split { children, .. } => children.iter_mut().any(|c| c.remove(id)),
            Node::Stack { children, active } => {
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

    /// Канонизация: пустые узлы убираются, `Stack` из 1 элемента → `Leaf`,
    /// вложенные `Split` одинаковой ориентации сливаются с перемножением долей.
    pub fn simplify(self) -> Option<Node> {
        match self {
            Node::Leaf(_) => Some(self),
            Node::Stack {
                mut children,
                active,
            } => match children.len() {
                0 => None,
                1 => children.pop().map(Node::Leaf),
                n => Some(Node::Stack {
                    children,
                    active: active.min(n - 1),
                }),
            },
            Node::Split {
                horizontal,
                children,
                ratios,
            } => {
                let n_before = children.len();
                let parent_shares = shares(&ratios, n_before);
                let mut kept: Vec<Node> = Vec::with_capacity(n_before);
                let mut kept_shares: Vec<f32> = Vec::with_capacity(n_before);
                for (child, share) in children.into_iter().zip(parent_shares) {
                    match child.simplify() {
                        None => {}
                        Some(Node::Split {
                            horizontal: h,
                            children: inner,
                            ratios: inner_ratios,
                        }) if h == horizontal => {
                            let inner_shares = shares(&inner_ratios, inner.len());
                            for (node, inner_share) in inner.into_iter().zip(inner_shares) {
                                kept.push(node);
                                kept_shares.push(share * inner_share);
                            }
                        }
                        Some(node) => {
                            kept.push(node);
                            kept_shares.push(share);
                        }
                    }
                }
                match kept.len() {
                    0 => None,
                    1 => kept.pop(),
                    n => {
                        let total: f32 = kept_shares.iter().sum();
                        let norm: Vec<f32> = if total > 0.0 {
                            kept_shares.iter().map(|x| x / total).collect()
                        } else {
                            vec![1.0 / n as f32; n]
                        };
                        let mut new_ratios = ratios_from_shares(&norm);
                        if new_ratios.len() != n - 1 {
                            new_ratios = vec![1.0 / n as f32; n - 1];
                        }
                        Some(Node::Split {
                            horizontal,
                            children: kept,
                            ratios: new_ratios,
                        })
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockTree {
    root: Node,
}

impl Default for DockTree {
    fn default() -> Self {
        Self::new()
    }
}

impl DockTree {
    pub fn new() -> Self {
        Self {
            root: Node::empty(),
        }
    }

    pub fn from_root(root: Node) -> Self {
        let mut t = Self { root };
        t.simplify();
        t
    }

    pub fn find_ref(&self, r: ComponentRef) -> Option<Component> {
        self.root.find_ref(r)
    }

    pub fn root(&self) -> &Node {
        &self.root
    }

    pub(crate) fn root_mut(&mut self) -> &mut Node {
        &mut self.root
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_empty()
    }

    pub fn panel_members(&self, id: ComponentId) -> Vec<ComponentId> {
        self.root.panel_members(id)
    }

    pub fn contains(&self, id: ComponentId) -> bool {
        self.root.contains(id)
    }

    pub fn get(&self, id: ComponentId) -> Option<Component> {
        self.root.get(id)
    }

    pub fn components(&self) -> Vec<Component> {
        let mut out = Vec::new();
        self.root.collect_components(&mut out);
        out
    }

    pub fn activate(&mut self, id: ComponentId) -> bool {
        self.root.activate(id)
    }

    pub fn push_tab(&mut self, comp: Component) {
        if self.root.is_empty() {
            self.root = Node::Leaf(comp);
            return;
        }
        let mut target = &mut self.root;
        while matches!(target, Node::Split { children, .. } if !children.is_empty()) {
            let Node::Split { children, .. } = target else {
                unreachable!()
            };
            target = &mut children[0];
        }
        Self::push_into_panel(target, comp);
        self.simplify();
    }

    fn push_into_panel(node: &mut Node, comp: Component) {
        match node {
            Node::Leaf(existing) => {
                let first = *existing;
                *node = Node::Stack {
                    children: vec![first, comp],
                    active: 1,
                };
            }
            Node::Stack { children, .. } if children.is_empty() => {
                *node = Node::Leaf(comp);
            }
            Node::Stack { children, active } => {
                if let Some(pos) = children.iter().position(|c| c.id == comp.id) {
                    *active = pos;
                } else {
                    children.push(comp);
                    *active = children.len() - 1;
                }
            }
            Node::Split { .. } => {}
        }
    }

    pub fn stack_with(&mut self, target: ComponentId, comp: Component) -> bool {
        let mut path = Vec::new();
        if !self.root.path_to_panel(target, &mut path) {
            return false;
        }
        let Some(node) = self.root.at_mut(&path) else {
            return false;
        };
        Self::push_into_panel(node, comp);
        self.simplify();
        true
    }

    fn scoped_path(&self, of: ComponentId, scope: Scope) -> Option<Vec<usize>> {
        let mut path = Vec::new();
        if !self.root.path_to_panel(of, &mut path) {
            return None;
        }
        if scope == Scope::Subtree {
            while let Some(&0) = path.last() {
                path.pop();
            }
        }
        Some(path)
    }

    pub fn split_beside(
        &mut self,
        of: ComponentId,
        scope: Scope,
        edge: Edge,
        comp: Component,
        ratio: f32,
    ) -> bool {
        if edge == Edge::Center {
            return self.stack_with(of, comp);
        }
        let Some(path) = self.scoped_path(of, scope) else {
            return false;
        };
        let Some(node) = self.root.at_mut(&path) else {
            return false;
        };
        let existing = std::mem::replace(node, Node::empty());
        let new_share = ratio.clamp(MIN_RATIO, 1.0 - MIN_RATIO);
        let horizontal = matches!(edge, Edge::Left | Edge::Right);
        let (children, first_ratio) = match edge {
            Edge::Left | Edge::Top => (vec![Node::Leaf(comp), existing], new_share),
            Edge::Right | Edge::Bottom => (vec![existing, Node::Leaf(comp)], 1.0 - new_share),
            Edge::Center => unreachable!(),
        };
        *node = Node::Split {
            horizontal,
            children,
            ratios: vec![first_ratio],
        };
        self.simplify();
        true
    }

    pub fn split_root(&mut self, edge: Edge, comp: Component, ratio: f32) {
        if self.root.is_empty() || edge == Edge::Center {
            self.push_tab(comp);
            return;
        }
        let existing = std::mem::replace(&mut self.root, Node::empty());
        let new_share = ratio.clamp(MIN_RATIO, 1.0 - MIN_RATIO);
        let horizontal = matches!(edge, Edge::Left | Edge::Right);
        let (children, first_ratio) = match edge {
            Edge::Left | Edge::Top => (vec![Node::Leaf(comp), existing], new_share),
            Edge::Right | Edge::Bottom => (vec![existing, Node::Leaf(comp)], 1.0 - new_share),
            Edge::Center => unreachable!(),
        };
        self.root = Node::Split {
            horizontal,
            children,
            ratios: vec![first_ratio],
        };
        self.simplify();
    }

    pub fn remove(&mut self, id: ComponentId) -> bool {
        let removed = self.root.remove(id);
        if removed {
            self.simplify();
        }
        removed
    }

    pub fn set_ratios(&mut self, of: ComponentId, scope: Scope, new_ratios: &[f32]) -> bool {
        let Some(path) = self.scoped_path(of, scope) else {
            return false;
        };
        let target: &[usize] = match scope {
            Scope::Subtree => &path,
            Scope::Panel => match path.split_last() {
                Some((_, parent)) => parent,
                None => return false,
            },
        };
        match self.root.at_mut(target) {
            Some(Node::Split {
                children, ratios, ..
            }) if children.len() == new_ratios.len() + 1 => {
                let sum: f32 = new_ratios.iter().sum();
                if new_ratios.iter().any(|r| !r.is_finite() || *r <= 0.0) || sum >= 1.0 {
                    return false;
                }
                *ratios = new_ratios.to_vec();
                true
            }
            _ => false,
        }
    }

    fn simplify(&mut self) {
        let old = std::mem::replace(&mut self.root, Node::empty());
        self.root = old.simplify().unwrap_or_else(Node::empty);
    }
}
