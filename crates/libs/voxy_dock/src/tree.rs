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
        let s = if i + 1 < n {
            ratios.get(i).copied().unwrap_or(1.0 / n as f32)
        } else {
            (1.0 - used).max(1e-6)
        };
        used += s;
        out.push(s);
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
        if let Some(node) = old.simplify() {
            self.root = node;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ComponentType;

    use super::*;

    fn c(id: u32) -> Component {
        Component {
            id: ComponentId(id),
            r#ref: ComponentRef::new(ComponentType("t"), u64::from(id)),
        }
    }

    fn id(n: u32) -> ComponentId {
        ComponentId(n)
    }

    /// `1` — Leaf, `S(1,2)@0` — Stack, `H[..]`/`V[..]` — Split.
    fn shape(node: &Node) -> String {
        match node {
            Node::Leaf(x) => x.id.0.to_string(),
            Node::Stack { children, active } => {
                let ids: Vec<_> = children.iter().map(|x| x.id.0.to_string()).collect();
                format!("S({})@{active}", ids.join(","))
            }
            Node::Split {
                horizontal,
                children,
                ..
            } => {
                let inner: Vec<_> = children.iter().map(shape).collect();
                format!(
                    "{}[{}]",
                    if *horizontal { "H" } else { "V" },
                    inner.join(",")
                )
            }
        }
    }

    fn ratios_of(node: &Node) -> Vec<f32> {
        match node {
            Node::Split { ratios, .. } => ratios.clone(),
            _ => Vec::new(),
        }
    }

    fn assert_invariants(node: &Node) {
        match node {
            Node::Leaf(_) => {}
            Node::Stack { children, active } => {
                assert!(children.len() >= 2, "Stack из <2 вкладок: {}", shape(node));
                assert!(*active < children.len());
            }
            Node::Split {
                horizontal,
                children,
                ratios,
            } => {
                for child in children {
                    if let Node::Split { horizontal: h, .. } = child {
                        assert_ne!(
                            h,
                            horizontal,
                            "вложенный Split той же ориентации: {}",
                            shape(node)
                        );
                    }
                }
                assert!(children.len() >= 2, "Split из <2 детей: {}", shape(node));
                assert_eq!(ratios.len(), children.len() - 1, "{}", shape(node));
                assert!(ratios.iter().all(|r| *r > 0.0 && *r < 1.0));
                assert!(shares(ratios, children.len()).iter().all(|s| *s > 0.0));
                children.iter().for_each(assert_invariants);
            }
        }
    }

    fn tree_of(ids: &[u32]) -> DockTree {
        let mut t = DockTree::new();
        for &n in ids {
            t.push_tab(c(n));
        }
        t
    }

    // ---- вкладки ----

    #[test]
    fn push_tab_builds_leaf_then_stack_with_new_tab_active() {
        let mut t = DockTree::new();
        assert!(t.is_empty());
        t.push_tab(c(1));
        assert_eq!(shape(t.root()), "1");
        t.push_tab(c(2));
        assert_eq!(shape(t.root()), "S(1,2)@1");
        t.push_tab(c(3));
        assert_eq!(shape(t.root()), "S(1,2,3)@2");
    }

    #[test]
    fn push_tab_goes_into_the_first_pane_of_a_split() {
        let mut t = tree_of(&[1]);
        assert!(t.split_beside(id(1), Scope::Panel, Edge::Right, c(2), 0.5));
        t.push_tab(c(3));
        assert_eq!(shape(t.root()), "H[S(1,3)@1,2]");
    }

    #[test]
    fn stack_with_turns_leaf_into_stack_and_appends_to_stack() {
        let mut t = tree_of(&[1]);
        assert!(t.stack_with(id(1), c(2)));
        assert!(t.stack_with(id(2), c(3)));
        assert_eq!(shape(t.root()), "S(1,2,3)@2");
        assert!(!t.stack_with(id(99), c(4)));
    }

    #[test]
    fn activate_selects_tab_even_inside_split() {
        let mut t = tree_of(&[1, 2]);
        t.split_beside(id(1), Scope::Panel, Edge::Right, c(3), 0.5);
        assert_eq!(shape(t.root()), "H[S(1,2)@1,3]");
        assert!(t.activate(id(1)));
        assert_eq!(shape(t.root()), "H[S(1,2)@0,3]");
        assert!(!t.activate(id(9)));
    }

    // ---- split ----

    #[test]
    fn split_edges_give_expected_order_and_orientation() {
        let cases = [
            (Edge::Left, "H[2,1]"),
            (Edge::Right, "H[1,2]"),
            (Edge::Top, "V[2,1]"),
            (Edge::Bottom, "V[1,2]"),
        ];
        for (edge, expected) in cases {
            let mut t = tree_of(&[1]);
            assert!(t.split_beside(id(1), Scope::Panel, edge, c(2), 0.4));
            assert_eq!(shape(t.root()), expected, "{edge:?}");
        }
    }

    #[test]
    fn split_ratio_is_the_share_of_the_new_panel() {
        let mut t = tree_of(&[1]);
        t.split_beside(id(1), Scope::Panel, Edge::Right, c(2), 0.3);
        let r = ratios_of(t.root());
        assert!((r[0] - 0.7).abs() < 1e-6, "{r:?}");

        let mut t = tree_of(&[1]);
        t.split_beside(id(1), Scope::Panel, Edge::Left, c(2), 0.3);
        let r = ratios_of(t.root());
        assert!((r[0] - 0.3).abs() < 1e-6, "{r:?}");
    }

    #[test]
    fn split_next_to_a_panel_of_a_same_orientation_split_flattens() {
        let mut t = tree_of(&[1]);
        t.split_beside(id(1), Scope::Panel, Edge::Right, c(2), 0.5);
        t.split_beside(id(2), Scope::Panel, Edge::Right, c(3), 0.5);
        assert_eq!(shape(t.root()), "H[1,2,3]");
        let s = shares(&ratios_of(t.root()), 3);
        assert!(
            (s[0] - 0.5).abs() < 1e-5 && (s[1] - 0.25).abs() < 1e-5 && (s[2] - 0.25).abs() < 1e-5,
            "{s:?}"
        );
        assert_invariants(t.root());
    }

    #[test]
    fn split_in_other_orientation_nests() {
        let mut t = tree_of(&[1]);
        t.split_beside(id(1), Scope::Panel, Edge::Right, c(2), 0.5);
        t.split_beside(id(2), Scope::Panel, Edge::Bottom, c(3), 0.5);
        assert_eq!(shape(t.root()), "H[1,V[2,3]]");
        assert_invariants(t.root());
    }

    #[test]
    fn split_root_appends_to_same_orientation_or_wraps() {
        let mut t = tree_of(&[1]);
        t.split_root(Edge::Right, c(2), 0.5);
        t.split_root(Edge::Right, c(3), 0.5);
        assert_eq!(shape(t.root()), "H[1,2,3]");
        t.split_root(Edge::Bottom, c(4), 0.25);
        assert_eq!(shape(t.root()), "V[H[1,2,3],4]");
        assert_invariants(t.root());

        let mut empty = DockTree::new();
        empty.split_root(Edge::Left, c(1), 0.5);
        assert_eq!(shape(empty.root()), "1");
    }

    #[test]
    fn subtree_scope_splits_the_whole_group_that_starts_with_the_component() {
        let mut t = tree_of(&[1]);
        t.split_beside(id(1), Scope::Panel, Edge::Bottom, c(2), 0.5);
        t.split_beside(id(1), Scope::Subtree, Edge::Right, c(3), 0.5);
        assert_eq!(shape(t.root()), "H[V[1,2],3]");

        let mut t2 = tree_of(&[1]);
        t2.split_beside(id(1), Scope::Panel, Edge::Bottom, c(2), 0.5);
        t2.split_beside(id(1), Scope::Panel, Edge::Right, c(3), 0.5);
        assert_eq!(shape(t2.root()), "V[H[1,3],2]");
    }

    #[test]
    fn center_edge_means_tab() {
        let mut t = tree_of(&[1]);
        assert!(t.split_beside(id(1), Scope::Panel, Edge::Center, c(2), 0.5));
        assert_eq!(shape(t.root()), "S(1,2)@1");
    }

    // ---- удаление ----

    #[test]
    fn removing_a_tab_leaves_embedded_leaf_not_one_tab_stack() {
        let mut t = tree_of(&[1, 2]);
        assert!(t.remove(id(1)));
        assert_eq!(shape(t.root()), "2");
    }

    #[test]
    fn removing_from_split_collapses_it() {
        let mut t = tree_of(&[1]);
        t.split_beside(id(1), Scope::Panel, Edge::Right, c(2), 0.5);
        assert!(t.remove(id(2)));
        assert_eq!(shape(t.root()), "1");
    }

    #[test]
    fn removing_the_only_component_leaves_empty_tree() {
        let mut t = tree_of(&[1]);
        assert!(t.remove(id(1)));
        assert!(t.is_empty());
        assert!(!t.remove(id(1)));
    }

    #[test]
    fn removal_keeps_active_in_range() {
        let mut t = tree_of(&[1, 2, 3]);
        t.activate(id(3));
        t.remove(id(3));
        assert_eq!(shape(t.root()), "S(1,2)@1");
    }

    // ---- доли ----

    #[test]
    fn set_ratios_targets_the_parent_split_or_the_subtree_itself() {
        let mut t = tree_of(&[1]);
        t.split_beside(id(1), Scope::Panel, Edge::Right, c(2), 0.5);
        t.split_beside(id(2), Scope::Panel, Edge::Right, c(3), 0.5);
        assert!(t.set_ratios(id(1), Scope::Panel, &[0.2, 0.3]));
        assert_eq!(ratios_of(t.root()), vec![0.2, 0.3]);
        assert!(!t.set_ratios(id(1), Scope::Panel, &[0.5]), "неверная длина");
        assert!(
            t.set_ratios(id(1), Scope::Subtree, &[0.6, 0.2]),
            "поддерево 1 = весь корень"
        );
        assert_eq!(ratios_of(t.root()), vec![0.6, 0.2]);
        let mut single = tree_of(&[1]);
        assert!(
            !single.set_ratios(id(1), Scope::Panel, &[0.5]),
            "нет родителя"
        );
    }

    #[test]
    fn nested_split_of_the_same_orientation_is_flattened_with_multiplied_shares() {
        let mut t = tree_of(&[1]);
        t.split_beside(id(1), Scope::Panel, Edge::Right, c(2), 0.5);
        t.split_beside(id(2), Scope::Panel, Edge::Bottom, c(3), 0.5);
        t.split_beside(id(3), Scope::Panel, Edge::Right, c(4), 0.5);
        assert_eq!(shape(t.root()), "H[1,V[2,H[3,4]]]");
        assert!(t.remove(id(2)));
        assert_eq!(shape(t.root()), "H[1,3,4]");
        let s = shares(&ratios_of(t.root()), 3);
        assert!(
            (s[0] - 0.5).abs() < 1e-5 && (s[1] - 0.25).abs() < 1e-5 && (s[2] - 0.25).abs() < 1e-5,
            "{s:?}"
        );
        assert_invariants(t.root());
    }

    #[test]
    fn panel_members_lists_all_tabs_of_the_panel() {
        let mut t = tree_of(&[1, 2]);
        t.split_beside(id(1), Scope::Panel, Edge::Right, c(3), 0.5);
        assert_eq!(t.panel_members(id(2)), vec![id(1), id(2)]);
        assert_eq!(t.panel_members(id(3)), vec![id(3)]);
        assert!(t.panel_members(id(9)).is_empty());
    }

    // ---- перебор ----

    /// Любая последовательность операций сохраняет инварианты и ровно тот же набор компонентов.
    #[test]
    fn random_operations_keep_invariants() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut rnd = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let edges = [
            Edge::Left,
            Edge::Right,
            Edge::Top,
            Edge::Bottom,
            Edge::Center,
        ];
        let mut t = tree_of(&[1]);
        let mut next = 2;
        for _ in 0..3000 {
            let comps = t.components();
            match rnd(6) {
                0..=2 if !comps.is_empty() => {
                    let of = comps[rnd(comps.len())].id;
                    let scope = if rnd(2) == 0 {
                        Scope::Panel
                    } else {
                        Scope::Subtree
                    };
                    assert!(t.split_beside(
                        of,
                        scope,
                        edges[rnd(5)],
                        c(next),
                        0.1 + 0.8 * rnd(100) as f32 / 100.0
                    ));
                    next += 1;
                }
                3 => {
                    t.push_tab(c(next));
                    next += 1;
                }
                4 => {
                    t.split_root(edges[rnd(5)], c(next), 0.5);
                    next += 1;
                }
                _ if comps.len() > 1 => {
                    let victim = comps[rnd(comps.len())].id;
                    assert!(t.remove(victim));
                }
                _ => {}
            }
            assert_invariants(t.root());
            let mut ids: Vec<_> = t.components().iter().map(|x| x.id.0).collect();
            let n = ids.len();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), n, "дубликаты id");
        }
    }
}
