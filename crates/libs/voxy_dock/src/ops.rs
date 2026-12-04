//! ЕДИНСТВЕННЫЙ путь изменения раскладки — [`DockOp`].

use crate::ids::*;
use crate::payload::*;
use crate::tree::Scope;
use crate::world::DockWorld;

/// На что направлена операция.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Target {
    /// Конкретный живой компонент.
    Id(ComponentId),
    /// Первый компонент с таким типом/параметром («справа от списка чатов»).
    Ref(ComponentRef),
    /// Именованный узел.
    Anchor(Anchor),
    /// Компонент, созданный N-й создающей операцией этого пакета (для записанных шагов).
    Created(usize),
    /// Всё пространство целиком (для `Split`: край пространства).
    Root(SpaceId),
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MoveTo {
    /// Рядом с панелью `near`: край или (для `Edge::Center`) вкладкой.
    Edge {
        near: Target,
        edge: Edge,
        ratio: f32,
    },
    /// Встроить в слот хозяина.
    Slot { host: Target, slot: SlotName },
    /// Вкладкой в пространство.
    Space { space: SpaceId },
}

/// Операция над раскладкой. Сериализуема (`serde`) — это и есть «последовательность шагов».
#[derive(Clone, PartialEq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DockOp {
    /// Открыть вкладкой в самую левую панель (singleton уже есть — активировать).
    Tab {
        space: SpaceId,
        comp: ComponentRef,
        name: Option<Anchor>,
    },
    /// Новая панель `edge` от панели/поддерева `of`; `ratio` — доля НОВОЙ панели.
    Split {
        of: Target,
        scope: Scope,
        edge: Edge,
        comp: ComponentRef,
        ratio: f32,
        name: Option<Anchor>,
    },
    /// Вкладкой в панель рядом с `of`.
    Stack {
        of: Target,
        comp: ComponentRef,
        name: Option<Anchor>,
    },
    /// Встроить в слот хозяина (вложенное пространство создаётся лениво).
    Embed {
        host: Target,
        slot: SlotName,
        comp: ComponentRef,
        name: Option<Anchor>,
    },
    /// Перенести существующий компонент (между любыми пространствами).
    Move {
        what: Target,
        to: MoveTo,
    },
    Close {
        what: Target,
    },
    Focus {
        what: Target,
    },
    /// Доли `Split` (см. [`crate::DockTree::set_ratios`]).
    SetRatio {
        of: Target,
        scope: Scope,
        ratios: Vec<f32>,
    },
}

impl DockOp {
    /// Создаёт ли операция новый компонент (участвует в нумерации `Target::Created`).
    pub fn creates(&self) -> bool {
        matches!(
            self,
            DockOp::Tab { .. } | DockOp::Split { .. } | DockOp::Stack { .. } | DockOp::Embed { .. }
        )
    }
}

#[derive(Clone, Debug, Default)]
pub struct OpOutcome {
    /// Созданный (или найденный, если singleton) компонент.
    pub created: Option<ComponentId>,
    pub events: Vec<DockEvent>,
}

/// Результат применения пакета операций / раскладки.
#[derive(Clone, Debug, Default)]
pub struct LayoutReport {
    pub created: Vec<ComponentId>,
    /// Что не удалось применить (устаревший снимок: тип удалён, слот не принимает…).
    pub skipped: Vec<(DockOp, DropError)>,
}

impl LayoutReport {
    pub fn is_clean(&self) -> bool {
        self.skipped.is_empty()
    }
}

/// Ручка на компонент: цепочки без ручного `Node::Split { .. }`.
pub struct NodeHandle<'w> {
    pub(crate) world: &'w mut DockWorld,
    pub(crate) id: ComponentId,
}

impl NodeHandle<'_> {
    pub fn id(&self) -> ComponentId {
        self.id
    }

    fn split(
        &mut self,
        scope: Scope,
        edge: Edge,
        ratio: f32,
        comp: ComponentRef,
    ) -> Result<NodeHandle<'_>, DropError> {
        let out = self.world.apply(DockOp::Split {
            of: Target::Id(self.id),
            scope,
            edge,
            comp,
            ratio,
            name: None,
        })?;
        let id = out.created.ok_or(DropError::UnknownTarget)?;
        Ok(NodeHandle {
            world: &mut *self.world,
            id,
        })
    }

    pub fn split_left(
        &mut self,
        ratio: f32,
        comp: ComponentRef,
    ) -> Result<NodeHandle<'_>, DropError> {
        self.split(Scope::Panel, Edge::Left, ratio, comp)
    }

    pub fn split_right(
        &mut self,
        ratio: f32,
        comp: ComponentRef,
    ) -> Result<NodeHandle<'_>, DropError> {
        self.split(Scope::Panel, Edge::Right, ratio, comp)
    }

    pub fn split_top(
        &mut self,
        ratio: f32,
        comp: ComponentRef,
    ) -> Result<NodeHandle<'_>, DropError> {
        self.split(Scope::Panel, Edge::Top, ratio, comp)
    }

    pub fn split_bottom(
        &mut self,
        ratio: f32,
        comp: ComponentRef,
    ) -> Result<NodeHandle<'_>, DropError> {
        self.split(Scope::Panel, Edge::Bottom, ratio, comp)
    }

    /// Поделить не панель, а всю группу, начинающуюся с этого компонента.
    pub fn split_group(
        &mut self,
        edge: Edge,
        ratio: f32,
        comp: ComponentRef,
    ) -> Result<NodeHandle<'_>, DropError> {
        self.split(Scope::Subtree, edge, ratio, comp)
    }

    /// Вкладкой рядом (в тот же `Stack`).
    pub fn stack(&mut self, comp: ComponentRef) -> Result<NodeHandle<'_>, DropError> {
        let out = self.world.apply(DockOp::Stack {
            of: Target::Id(self.id),
            comp,
            name: None,
        })?;
        let id = out.created.ok_or(DropError::UnknownTarget)?;
        Ok(NodeHandle {
            world: &mut *self.world,
            id,
        })
    }

    /// Встроить внутрь этого компонента (в его слот).
    pub fn embed(
        &mut self,
        slot: SlotName,
        comp: ComponentRef,
    ) -> Result<NodeHandle<'_>, DropError> {
        let out = self.world.apply(DockOp::Embed {
            host: Target::Id(self.id),
            slot,
            comp,
            name: None,
        })?;
        let id = out.created.ok_or(DropError::UnknownTarget)?;
        Ok(NodeHandle {
            world: &mut *self.world,
            id,
        })
    }

    pub fn named(&mut self, name: Anchor) -> &mut Self {
        self.world.set_anchor(Some(name), self.id);
        self
    }

    /// Задать доли родительского сплита этой панели.
    pub fn ratios(&mut self, ratios: &[f32]) -> Result<&mut Self, DropError> {
        self.world.apply(DockOp::SetRatio {
            of: Target::Id(self.id),
            scope: Scope::Panel,
            ratios: ratios.to_vec(),
        })?;
        Ok(self)
    }

    pub fn focus(&mut self) -> &mut Self {
        let _ = self.world.apply(DockOp::Focus {
            what: Target::Id(self.id),
        });
        self
    }

    pub fn close(self) -> Result<(), DropError> {
        self.world
            .apply(DockOp::Close {
                what: Target::Id(self.id),
            })
            .map(|_| ())
    }
}

/// Точка входа для кода: `world.root().tab(..)`. Методы потребляют `self`, поэтому возвращаемая
/// ручка привязана к миру, а не к временному `SpaceHandle`.
pub struct SpaceHandle<'w> {
    pub(crate) world: &'w mut DockWorld,
    pub(crate) space: SpaceId,
}

impl<'w> SpaceHandle<'w> {
    pub fn tab(self, comp: ComponentRef) -> Result<NodeHandle<'w>, DropError> {
        let out = self.world.apply(DockOp::Tab {
            space: self.space,
            comp,
            name: None,
        })?;
        let id = out.created.ok_or(DropError::UnknownTarget)?;
        Ok(NodeHandle {
            world: self.world,
            id,
        })
    }

    /// Новая панель у края всего пространства.
    pub fn split_root(
        self,
        edge: Edge,
        ratio: f32,
        comp: ComponentRef,
    ) -> Result<NodeHandle<'w>, DropError> {
        let out = self.world.apply(DockOp::Split {
            of: Target::Root(self.space),
            scope: Scope::Panel,
            edge,
            comp,
            ratio,
            name: None,
        })?;
        let id = out.created.ok_or(DropError::UnknownTarget)?;
        Ok(NodeHandle {
            world: self.world,
            id,
        })
    }

    pub fn find(self, comp: ComponentRef) -> Option<NodeHandle<'w>> {
        let id = self.world.find(comp)?;
        Some(NodeHandle {
            world: self.world,
            id,
        })
    }

    pub fn anchor(self, name: Anchor) -> Option<NodeHandle<'w>> {
        let id = self.world.anchor(name)?;
        Some(NodeHandle {
            world: self.world,
            id,
        })
    }
}
