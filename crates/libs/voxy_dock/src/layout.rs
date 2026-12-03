//! Раскладка как данные: «кэшированная копия» интерфейса любой вложенности.

use crate::ids::*;
use crate::ops::*;
use crate::payload::Edge;
use crate::tree::{Node, Scope};
use crate::world::DockWorld;

/// Компонент в раскладке: что это, как называется узел и что встроено в его слоты.
#[derive(Clone, PartialEq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Entry {
    pub comp: ComponentRef,
    pub name: Option<Anchor>,
    pub embeds: Vec<(SlotName, Layout)>,
}

impl Entry {
    pub fn new(comp: ComponentRef) -> Self {
        Self {
            comp,
            name: None,
            embeds: Vec::new(),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Layout {
    Leaf(Entry),
    Tabs {
        entries: Vec<Entry>,
        active: usize,
    },
    Split {
        horizontal: bool,
        ratios: Vec<f32>,
        children: Vec<Layout>,
    },
}

impl Layout {
    pub fn leaf(comp: ComponentRef) -> Self {
        Layout::Leaf(Entry::new(comp))
    }

    pub fn tabs(comps: impl IntoIterator<Item = ComponentRef>) -> Self {
        Layout::Tabs {
            entries: comps.into_iter().map(Entry::new).collect(),
            active: usize::MAX,
        }
    }

    pub fn hsplit(ratios: &[f32], children: Vec<Layout>) -> Self {
        Layout::Split {
            horizontal: true,
            ratios: ratios.to_vec(),
            children,
        }
    }

    pub fn vsplit(ratios: &[f32], children: Vec<Layout>) -> Self {
        Layout::Split {
            horizontal: false,
            ratios: ratios.to_vec(),
            children,
        }
    }

    fn first_entry(&self) -> Option<&Entry> {
        match self {
            Layout::Leaf(e) => Some(e),
            Layout::Tabs { entries, .. } => entries.first(),
            Layout::Split { children, .. } => children.first().and_then(Layout::first_entry),
        }
    }

    fn first_entry_mut(&mut self) -> Option<&mut Entry> {
        match self {
            Layout::Leaf(e) => Some(e),
            Layout::Tabs { entries, .. } => entries.first_mut(),
            Layout::Split { children, .. } => children.first_mut().and_then(Layout::first_entry_mut),
        }
    }

    pub fn named(mut self, name: Anchor) -> Self {
        if let Some(e) = self.first_entry_mut() {
            e.name = Some(name);
        }
        self
    }

    pub fn embed(mut self, slot: SlotName, inner: Layout) -> Self {
        if let Some(e) = self.first_entry_mut() {
            e.embeds.push((slot, inner));
        }
        self
    }

    pub fn active(mut self, index: usize) -> Self {
        if let Layout::Tabs { active, .. } = &mut self {
            *active = index;
        }
        self
    }

    /// Layout → линейный список операций для пространства `space`.
    pub fn to_ops(&self, space: SpaceId) -> Vec<DockOp> {
        let mut builder = OpBuilder::default();
        builder.emit(self, &Place::First(space));
        builder.ops
    }
}

#[derive(Default)]
struct OpBuilder {
    ops: Vec<DockOp>,
    count: usize,
}

enum Place {
    First(SpaceId),
    InSlot { host: usize, slot: SlotName },
}

impl OpBuilder {
    fn push_creating(&mut self, op: DockOp) -> usize {
        self.ops.push(op);
        let idx = self.count;
        self.count += 1;
        idx
    }

    fn emit_embeds(&mut self, host: usize, e: &Entry) {
        for (slot, inner) in &e.embeds {
            self.emit(inner, &Place::InSlot { host, slot: *slot });
        }
    }

    fn emit(&mut self, layout: &Layout, place: &Place) -> Option<usize> {
        let entry = layout.first_entry()?;
        let op = match *place {
            Place::First(space) => DockOp::Tab {
                space,
                comp: entry.comp,
                name: entry.name,
            },
            Place::InSlot { host, slot } => DockOp::Embed {
                host: Target::Created(host),
                slot,
                comp: entry.comp,
                name: entry.name,
            },
        };
        let idx = self.push_creating(op);
        self.emit_embeds(idx, entry);
        self.expand(layout, idx);
        Some(idx)
    }

    fn expand(&mut self, layout: &Layout, first: usize) {
        match layout {
            Layout::Leaf(_) => {}
            Layout::Tabs { entries, active } => {
                if entries.is_empty() {
                    return;
                }
                let mut idxs = vec![first];
                for e in &entries[1..] {
                    let idx = self.push_creating(DockOp::Stack {
                        of: Target::Created(first),
                        comp: e.comp,
                        name: e.name,
                    });
                    self.emit_embeds(idx, e);
                    idxs.push(idx);
                }
                if *active < entries.len() - 1 {
                    self.ops.push(DockOp::Focus {
                        what: Target::Created(idxs[*active]),
                    });
                }
            }
            Layout::Split {
                horizontal,
                ratios,
                children,
            } => {
                let edge = if *horizontal { Edge::Right } else { Edge::Bottom };
                let mut firsts: Vec<Option<usize>> = vec![Some(first)];
                for child in &children[1..] {
                    let placed = child.first_entry().map(|entry| {
                        let prev = firsts.iter().rev().flatten().next().copied().unwrap_or(first);
                        let idx = self.push_creating(DockOp::Split {
                            of: Target::Created(prev),
                            scope: Scope::Panel,
                            edge,
                            comp: entry.comp,
                            ratio: 0.5,
                            name: entry.name,
                        });
                        self.emit_embeds(idx, entry);
                        idx
                    });
                    firsts.push(placed);
                }
                self.ops.push(DockOp::SetRatio {
                    of: Target::Created(first),
                    scope: Scope::Panel,
                    ratios: ratios.clone(),
                });
                for (child, f) in children.iter().zip(firsts) {
                    if let Some(f) = f {
                        self.expand(child, f);
                    }
                }
            }
        }
    }
}

impl DockWorld {
    fn entry_of(&self, comp: crate::ids::Component) -> Entry {
        let embeds = self
            .embed_spaces_of(comp.id)
            .into_iter()
            .filter_map(|(slot, space)| {
                let layout = self.tree_layout(space)?;
                Some((slot, layout))
            })
            .collect();
        Entry {
            comp: comp.r#ref,
            name: self.anchor_of(comp.id),
            embeds,
        }
    }

    fn node_layout(&self, node: &Node) -> Layout {
        match node {
            Node::Leaf(c) => Layout::Leaf(self.entry_of(*c)),
            Node::Stack { children, active } => Layout::Tabs {
                entries: children.iter().map(|c| self.entry_of(*c)).collect(),
                active: *active,
            },
            Node::Split {
                horizontal,
                children,
                ratios,
            } => Layout::Split {
                horizontal: *horizontal,
                ratios: ratios.clone(),
                children: children.iter().map(|n| self.node_layout(n)).collect(),
            },
        }
    }

    fn tree_layout(&self, space: SpaceId) -> Option<Layout> {
        let tree = self.tree(space)?;
        if tree.is_empty() {
            return None;
        }
        Some(self.node_layout(tree.root()))
    }

    /// Снимок раскладки корневого пространства со всеми вложенными слотами.
    pub fn snapshot(&self) -> Layout {
        self.tree_layout(self.root_space()).unwrap_or(Layout::Tabs {
            entries: Vec::new(),
            active: 0,
        })
    }

    /// Заменить раскладку: закрывает всё текущее и строит `layout`.
    pub fn apply_layout(&mut self, layout: &Layout) -> LayoutReport {
        self.clear();
        let ops = layout.to_ops(self.root_space());
        self.apply_all(&ops)
    }
}
