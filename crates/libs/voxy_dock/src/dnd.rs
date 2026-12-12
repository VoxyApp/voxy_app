use egui::Pos2;

use crate::caps::*;
use crate::geometry::{edge_for_pointer, ghost_rect};
use crate::ids::*;
use crate::ops::*;
use crate::payload::*;
use crate::world::*;

enum Verdict {
    Use(DropPreview),
    Skip,
    Stop,
}

impl DockWorld {
    pub fn resolve_drag(&mut self, pointer: Pos2) -> Option<DropPreview> {
        let session = self.drag.clone()?;

        self.drag_candidates.clear();
        self.drag_candidates.extend(
            self.hits
                .iter()
                .enumerate()
                .filter_map(|(idx, h)| h.rect.contains(pointer).then_some(idx)),
        );

        if self.drag_candidates.is_empty() {
            return None;
        }

        self.drag_candidates.sort_unstable_by_key(|&idx| {
            let h = &self.hits[idx];
            let kind_rank = match h.kind {
                HitKind::Slot { .. } => 0u8,
                HitKind::PanelEdges { .. } => 1u8,
            };
            (std::cmp::Reverse(h.depth), kind_rank)
        });

        for i in 0..self.drag_candidates.len() {
            let region = self.hits[self.drag_candidates[i]];
            match self.verdict(&region, &session, pointer) {
                Verdict::Use(preview) => return Some(preview),
                Verdict::Skip => continue,
                Verdict::Stop => return None,
            }
        }
        None
    }

    fn denied(rect: egui::Rect, intent: DropIntent, message: &'static str) -> Verdict {
        Verdict::Use(DropPreview {
            rect,
            intent,
            label: Some(Hint::denied(message)),
            tone: Tone::Denied,
            allowed: false,
        })
    }

    fn verdict(&self, region: &HitRegion, drag: &DragSession, pointer: Pos2) -> Verdict {
        match region.kind {
            HitKind::Slot { host, slot } => self.slot_verdict(region, host, slot, drag),
            HitKind::PanelEdges { space, near } => {
                self.panel_verdict(region, space, near, drag, pointer)
            }
        }
    }

    fn slot_verdict(
        &self,
        region: &HitRegion,
        host: ComponentId,
        slot: SlotName,
        drag: &DragSession,
    ) -> Verdict {
        let Some(host_comp) = self.component(host) else {
            return Verdict::Skip;
        };
        let caps = self.caps_or_default(host_comp.ty());
        let Some(spec) = caps.slot(slot).copied() else {
            return Verdict::Skip;
        };
        let dragged_ref = match drag.payload {
            DragPayload::Component(id) => self.component(id).map(|c| c.r#ref),
            _ => None,
        };

        if let (DragPayload::Component(id), SlotKind::Embed { .. }) = (drag.payload, spec.kind)
            && self
                .embed_space(host, slot)
                .is_some_and(|sp| self.space_of(id) == Some(sp))
        {
            // Компонент и так лежит в этом слоте: отпускание здесь отменяет перетаскивание.
            // `Skip` проваливал бы указатель на панель хозяина и делал split всей панели.
            return Verdict::Stop;
        }

        let res = match (spec.kind, spec.policy, drag.payload, dragged_ref) {
            (
                SlotKind::Embed { .. },
                DropPolicy::Embed | DropPolicy::Replace,
                DragPayload::Component(id),
                Some(r),
            ) => {
                self.check_embed(r, Some(id), &host_comp, slot)
                    .map(|_| DropIntent::Embed { host, slot })
            }
            (SlotKind::Embed { .. }, DropPolicy::Embed | DropPolicy::Replace, _, _) => {
                Err(DropError::NotAccepted)
            }
            _ => self
                .check_slot_payload(drag.payload, dragged_ref, &host_comp, slot)
                .map(|_| DropIntent::Notify { host, slot }),
        };

        match res {
            Ok(intent) => {
                let hint = (spec.hint)(&HintCx {
                    payload: &drag.payload,
                    dragged: dragged_ref,
                    host: &host_comp,
                });
                Verdict::Use(DropPreview {
                    rect: region.rect,
                    intent,
                    tone: hint.tone,
                    label: Some(hint),
                    allowed: true,
                })
            }
            Err(_) => match spec.on_reject {
                OnReject::FallThrough => Verdict::Skip,
                OnReject::Block(message) => {
                    Self::denied(region.rect, DropIntent::Notify { host, slot }, message)
                }
            },
        }
    }

    fn panel_verdict(
        &self,
        region: &HitRegion,
        space: SpaceId,
        near: ComponentId,
        drag: &DragSession,
        pointer: Pos2,
    ) -> Verdict {
        let DragPayload::Component(dragged) = drag.payload else {
            return Verdict::Skip;
        };
        let (Some(tree), Some(dragged_comp)) = (self.tree(space), self.component(dragged)) else {
            return Verdict::Skip;
        };
        let members = tree.panel_members(near);
        let edge = edge_for_pointer(region.rect, pointer);

        let target = if members.contains(&dragged) {
            if members.len() == 1 || edge == Edge::Center {
                return Verdict::Stop;
            }
            match members.iter().copied().find(|m| *m != dragged) {
                Some(other) => other,
                None => return Verdict::Stop,
            }
        } else {
            near
        };

        let mut label = None;
        let mut tone = Tone::Neutral;

        if let Some(SpaceOwner::Host { component, slot }) = self.owner(space)
            && self.space_of(dragged) != Some(space)
            && let Some(host) = self.component(component)
        {
            match self.check_embed(dragged_comp.r#ref, Some(dragged), &host, slot) {
                Ok(spec) => {
                    let hint = (spec.hint)(&HintCx {
                        payload: &drag.payload,
                        dragged: Some(dragged_comp.r#ref),
                        host: &host,
                    });
                    tone = hint.tone;
                    label = Some(hint);
                }
                Err(_) => {
                    let spec = self.caps_or_default(host.ty()).slot(slot).copied();
                    return match spec.map(|s| s.on_reject) {
                        Some(OnReject::Block(message)) => Self::denied(
                            region.rect,
                            DropIntent::Tab {
                                space,
                                near: target,
                            },
                            message,
                        ),
                        _ => Verdict::Skip,
                    };
                }
            }
        }

        let intent = if edge == Edge::Center {
            DropIntent::Tab {
                space,
                near: target,
            }
        } else {
            DropIntent::Split {
                space,
                near: target,
                edge,
            }
        };

        Verdict::Use(DropPreview {
            rect: ghost_rect(region.rect, edge),
            intent,
            label,
            tone,
            allowed: true,
        })
    }

    pub fn commit_preview(&mut self, preview: &DropPreview) {
        if !preview.allowed {
            return;
        }
        let Some(drag) = self.drag.clone() else {
            return;
        };
        match (preview.intent, drag.payload) {
            (DropIntent::Split { near, edge, .. }, DragPayload::Component(id)) => {
                self.defer(DockOp::Move {
                    what: Target::Id(id),
                    to: MoveTo::Edge {
                        near: Target::Id(near),
                        edge,
                        ratio: 0.5,
                    },
                });
            }
            (DropIntent::Tab { near, .. }, DragPayload::Component(id)) => {
                self.defer(DockOp::Move {
                    what: Target::Id(id),
                    to: MoveTo::Edge {
                        near: Target::Id(near),
                        edge: Edge::Center,
                        ratio: 0.5,
                    },
                });
            }
            (DropIntent::Embed { host, slot }, DragPayload::Component(id)) => {
                self.defer(DockOp::Move {
                    what: Target::Id(id),
                    to: MoveTo::Slot {
                        host: Target::Id(host),
                        slot,
                    },
                });
            }
            (DropIntent::Notify { host, slot }, payload) => {
                self.events.push(DockEvent::DroppedOnSlot {
                    host,
                    slot,
                    payload,
                });
                let consume = self
                    .component(host)
                    .and_then(|c| self.caps_or_default(c.ty()).slot(slot).map(|s| s.policy))
                    == Some(DropPolicy::Consume);
                if let (true, DragPayload::Component(id)) = (consume, payload) {
                    self.defer(DockOp::Close {
                        what: Target::Id(id),
                    });
                }
            }
            _ => {}
        }
    }

    pub fn commit(&mut self, preview: &DropPreview) -> Result<Vec<DockEvent>, DropError> {
        if !preview.allowed || preview.tone == Tone::Denied {
            return Err(DropError::NotAccepted);
        }
        let session = self.drag.clone().ok_or(DropError::UnknownTarget)?;
        match preview.intent {
            DropIntent::Split { near, edge, .. } => {
                let DragPayload::Component(id) = session.payload else {
                    return Err(DropError::NotAccepted);
                };
                let out = self.apply(DockOp::Move {
                    what: Target::Id(id),
                    to: MoveTo::Edge {
                        near: Target::Id(near),
                        edge,
                        ratio: 0.5,
                    },
                })?;
                Ok(out.events)
            }
            DropIntent::Tab { near, .. } => {
                let DragPayload::Component(id) = session.payload else {
                    return Err(DropError::NotAccepted);
                };
                let out = self.apply(DockOp::Move {
                    what: Target::Id(id),
                    to: MoveTo::Edge {
                        near: Target::Id(near),
                        edge: Edge::Center,
                        ratio: 0.5,
                    },
                })?;
                Ok(out.events)
            }
            DropIntent::Embed { host, slot } => {
                let DragPayload::Component(id) = session.payload else {
                    return Err(DropError::NotAccepted);
                };
                let out = self.apply(DockOp::Move {
                    what: Target::Id(id),
                    to: MoveTo::Slot {
                        host: Target::Id(host),
                        slot,
                    },
                })?;
                Ok(out.events)
            }
            DropIntent::Notify { host, slot } => {
                let host_comp = self.component(host).ok_or(DropError::UnknownTarget)?;
                let dragged_ref = match session.payload {
                    DragPayload::Component(id) => self.component(id).map(|c| c.r#ref),
                    _ => None,
                };
                let spec =
                    self.check_slot_payload(session.payload, dragged_ref, &host_comp, slot)?;

                if let DragPayload::Component(id) = session.payload
                    && spec.policy == DropPolicy::Consume
                {
                    let _ = self.apply(DockOp::Close {
                        what: Target::Id(id),
                    })?;
                }

                let ev = DockEvent::DroppedOnSlot {
                    host,
                    slot,
                    payload: session.payload,
                };
                self.events.push(ev);
                Ok(vec![ev])
            }
        }
    }
}
