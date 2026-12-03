//! Разрешение drag & drop после отрисовки кадра: приоритеты глубины, слотов и краёв панелей.

use egui::Pos2;

use crate::caps::*;
use crate::geometry::{edge_for_pointer, ghost_rect};
use crate::ids::*;
use crate::ops::*;
use crate::payload::*;
use crate::world::*;

impl DockWorld {
    /// Выбрать зону под курсором по итогам зарегистрированных `HitRegion` кадра:
    /// 1. Отбрасываем зоны без курсора;
    /// 2. Максимальная `depth` (вложенное пространство всегда «над» внешним);
    /// 3. Внутри одной `depth` — `Slot` приоритетнее `PanelEdges`;
    /// 4. Если слот отклонил payload: `OnReject::Block(msg)` → красная подсветка,
    ///    `OnReject::FallThrough` → пропускаем слот и переходим к панели под ним.
    pub fn resolve_drag(&mut self, pointer: Pos2) -> Option<DropPreview> {
        let session = self.drag.as_ref()?;

        // Очищаем буфер без освобождения выделенной capacity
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

        // Сортируем индексы по глубине (сверху вниз) и приоритету (Slot перед PanelEdges)
        self.drag_candidates.sort_unstable_by_key(|&idx| {
            let h = &self.hits[idx];
            let kind_rank = match h.kind {
                HitKind::Slot { .. } => 0u8,
                HitKind::PanelEdges { .. } => 1u8,
            };
            (std::cmp::Reverse(h.depth), kind_rank)
        });

        let dragged_comp = match session.payload {
            DragPayload::Component(id) => self.component(id),
            _ => None,
        };

        // Итерируемся по индексам, не держа заимствование на self.drag_candidates
        for i in 0..self.drag_candidates.len() {
            let hit = self.hits[self.drag_candidates[i]];

            match hit.kind {
                HitKind::Slot { host, slot } => {
                    let Some(host_comp) = self.component(host) else {
                        continue;
                    };
                    let Ok(caps) = self.caps_for(host_comp.ty()) else {
                        continue;
                    };
                    let Some(spec) = caps.slot(slot) else {
                        continue;
                    };

                    let check = match spec.policy {
                        DropPolicy::Embed => match dragged_comp {
                            Some(child) => self
                                .check_embed(child.r#ref, Some(child.id), &host_comp, slot)
                                .map(|_| ()),
                            None => Err(DropError::NotAccepted),
                        },
                        DropPolicy::Notify | DropPolicy::Consume => self
                            .check_slot_payload(
                                session.payload,
                                dragged_comp.map(|c| c.r#ref),
                                &host_comp,
                                slot,
                            )
                            .map(|_| ()),
                    };

                    match check {
                        Ok(()) => {
                            let hint = (spec.hint)(&HintCx {
                                payload: &session.payload,
                                host: &host_comp,
                            });
                            let intent = match spec.policy {
                                DropPolicy::Embed => DropIntent::Embed { host, slot },
                                DropPolicy::Notify | DropPolicy::Consume => {
                                    DropIntent::Notify { host, slot }
                                }
                            };
                            return Some(DropPreview {
                                rect: hit.rect,
                                intent,
                                label: Some(hint),
                                tone: Tone::Allowed,
                            });
                        }
                        Err(_) => match spec.on_reject {
                            OnReject::FallThrough => continue,
                            OnReject::Block(msg) => {
                                return Some(DropPreview {
                                    rect: hit.rect,
                                    intent: DropIntent::Notify { host, slot },
                                    label: Some(Hint::new_static(msg, Tone::Denied)),
                                    tone: Tone::Denied,
                                });
                            }
                        },
                    }
                }

                HitKind::PanelEdges { space, near } => {
                    let DragPayload::Component(dragged_id) = session.payload else {
                        continue;
                    };
                    if dragged_id == near {
                        continue;
                    }
                    if let Some(child) = dragged_comp
                        && self
                            .check_space_accepts(space, child.r#ref, Some(child.id))
                            .is_err()
                    {
                        continue;
                    }

                    let edge = edge_for_pointer(hit.rect, pointer);
                    let rect = ghost_rect(hit.rect, edge);
                    let (intent, label) = if edge == Edge::Center {
                        (
                            DropIntent::Tab { space, near },
                            Some(Hint::new_static("Во вкладки", Tone::Neutral)),
                        )
                    } else {
                        (DropIntent::Split { space, near, edge }, None)
                    };
                    return Some(DropPreview {
                        rect,
                        intent,
                        label,
                        tone: Tone::Neutral,
                    });
                }
            }
        }

        None
    }

    /// Выполнить drop по вычисленному `preview`.
    pub fn commit(&mut self, preview: &DropPreview) -> Result<Vec<DockEvent>, DropError> {
        if preview.tone == Tone::Denied {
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
