//! Правила встраивания и drop-а — всё «можно/нельзя» в одном месте.

use crate::caps::*;
use crate::ids::*;
use crate::payload::*;
use crate::world::*;

impl DockWorld {
    /// Является ли `comp` потомком `ancestor`.
    pub fn is_descendant_of(&self, comp: ComponentId, ancestor: ComponentId) -> bool {
        let mut current = comp;
        while let Some(space) = self.space_of(current) {
            match self.owner(space) {
                Some(SpaceOwner::Host { component, .. }) => {
                    if component == ancestor {
                        return true;
                    }
                    current = component;
                }
                _ => return false,
            }
        }
        false
    }

    /// Сколько уровней вложенности лежит ПОД компонентом (0 — в его слотах ничего нет).
    pub fn embed_height(&self, id: ComponentId) -> u8 {
        self.embed_spaces_of(id)
            .into_iter()
            .filter_map(|(_, space)| self.tree(space))
            .flat_map(|tree| tree.components())
            .map(|c| self.embed_height(c.id).saturating_add(1))
            .max()
            .unwrap_or(0)
    }

    /// Можно ли встроить `child` в слот `slot` компонента `host`.
    pub fn check_embed(
        &self,
        child: ComponentRef,
        child_id: Option<ComponentId>,
        host: &Component,
        slot: SlotName,
    ) -> Result<SlotSpec, DropError> {
        let host_caps = self.caps_for(host.ty())?;
        let spec = *host_caps.slot(slot).ok_or(DropError::UnknownSlot)?;
        if !matches!(spec.kind, SlotKind::Embed { .. }) {
            return Err(DropError::UnknownSlot);
        }
        let child_caps = self.caps_for(child.ty)?;

        match child_caps.embeddable {
            Embeddable::No => return Err(DropError::NotAccepted),
            Embeddable::OnlyIn(hosts) if !hosts.contains(&host.ty()) => {
                return Err(DropError::NotAccepted);
            }
            _ => {}
        }

        let accepted = match spec.accepts {
            AcceptRule::Any => true,
            AcceptRule::Types(types) => types.contains(&child.ty),
            AcceptRule::Payload(f) => f(&DragPayload::Component(
                child_id.unwrap_or(ComponentId(u32::MAX)),
            )),
        };
        if !accepted {
            return Err(DropError::NotAccepted);
        }

        if let Some(cid) = child_id
            && (cid == host.id || self.is_descendant_of(host.id, cid))
        {
            return Err(DropError::WouldCreateCycle);
        }

        let host_space = self.space_of(host.id).ok_or(DropError::UnknownTarget)?;
        if self.depth_of(host_space).saturating_add(1) > self.config.max_embed_depth {
            return Err(DropError::DepthLimit);
        }

        let below = child_id.map_or(0, |cid| self.embed_height(cid));
        if self
            .depth_of(host_space)
            .saturating_add(1)
            .saturating_add(below)
            > self.config.max_embed_depth
        {
            return Err(DropError::DepthLimit);
        }

        if child_caps.singleton
            && let Some(existing) = self.find(child)
            && Some(existing) != child_id
        {
            return Err(DropError::Singleton);
        }

        if let Some(max) = spec.max_children {
            let target = self.embed_space(host.id, slot);
            let count = target.and_then(|sp| self.tree(sp)).map_or(0, |t| {
                t.components()
                    .iter()
                    .filter(|c| Some(c.id) != child_id)
                    .count()
            });
            if count >= max && spec.policy != DropPolicy::Replace {
                return Err(DropError::SlotFull);
            }
        }
        Ok(spec)
    }

    /// Принимает ли слот не-встраиваемое (пользователь, файл) или компонент с политикой
    /// `Notify`/`Consume`.
    pub fn check_slot_payload(
        &self,
        payload: DragPayload,
        dragged: Option<ComponentRef>,
        host: &Component,
        slot: SlotName,
    ) -> Result<SlotSpec, DropError> {
        let host_caps = self.caps_for(host.ty())?;
        let spec = *host_caps.slot(slot).ok_or(DropError::UnknownSlot)?;
        let accepted = match spec.accepts {
            AcceptRule::Any => true,
            AcceptRule::Types(types) => dragged.is_some_and(|d| types.contains(&d.ty)),
            AcceptRule::Payload(f) => f(&payload),
        };
        if accepted {
            Ok(spec)
        } else {
            Err(DropError::NotAccepted)
        }
    }

    pub(crate) fn check_space_accepts(
        &self,
        space: SpaceId,
        child: ComponentRef,
        child_id: Option<ComponentId>,
    ) -> Result<(), DropError> {
        match self.owner(space) {
            Some(SpaceOwner::Host { component, slot }) => {
                if let Some(id) = child_id
                    && self.space_of(id) == Some(space)
                {
                    return Ok(());
                }
                let host = self.component(component).ok_or(DropError::UnknownTarget)?;
                self.check_embed(child, child_id, &host, slot).map(|_| ())
            }
            Some(SpaceOwner::Root) => {
                if let Some(id) = child_id
                    && self.space_of(id) == Some(space)
                {
                    return Ok(());
                }
                let caps = self.caps_for(child.ty)?;
                if caps.singleton
                    && let Some(existing) = self.find(child)
                    && Some(existing) != child_id
                {
                    return Err(DropError::Singleton);
                }
                Ok(())
            }
            None => Err(DropError::UnknownTarget),
        }
    }
}
