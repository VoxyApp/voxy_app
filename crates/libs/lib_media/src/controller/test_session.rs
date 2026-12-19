//! Диагностическая сессия `TestEngine` поверх живого `AudioEngine<ControllerNode>`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lib_utils::time::Instant;
use rustc_hash::FxHashSet;

use crate::engine::{AudioEngine, NodeId, TopicId};
use crate::{Error, Result};

use super::effects::{ControllerNode, SanityNode};
use super::presets::Preset;

/// Активная сессия тестирования: хранит счётчик нарушений (без паник на RT).
pub struct TestSession {
    pub preset: Preset,
    pub violations: Arc<AtomicU64>,
    pub started: Instant,
    attached_nodes: Vec<NodeId>,
}

impl TestSession {
    /// Подключает тестовые узлы из пресета Tap-веткой через отдельный `draft + apply_draft`.
    pub fn attach(engine: &mut AudioEngine<ControllerNode>, preset: Preset) -> Result<Self> {
        // Топики пресета обязаны существовать в живом графе: иначе тестовый узел молча
        // не получал бы кадров и сессия выглядела бы рабочей, ничего не проверяя.
        let live: FxHashSet<TopicId> =
            engine.with_route(|route| route.topic_of.values().copied().collect());
        let mut test_nodes = 0usize;
        for node in preset.diff.nodes.iter().filter(|n| n.is_test) {
            test_nodes += 1;
            if let Some(tp) = node.input_topics.iter().find(|tp| !live.contains(tp)) {
                return Err(Error::Preset(format!(
                    "test node taps unknown topic {tp}: preset does not match the live graph"
                )));
            }
        }
        if test_nodes == 0 {
            return Err(Error::Preset("preset contains no test nodes".into()));
        }

        let violations = Arc::new(AtomicU64::new(0));
        let mut attached_nodes = Vec::new();
        let mut draft = engine.draft();

        for node in &preset.diff.nodes {
            if !node.is_test {
                continue;
            }
            let sanity = SanityNode::new(
                Arc::clone(&violations),
                preset.expectations.sanity_bounds.max_abs_sample.max(1.0),
            );
            let test_id = NodeId::new_v4();
            draft.add_node(test_id, ControllerNode::Sanity(sanity), None);
            for &tp in &node.input_topics {
                draft.subscribe(test_id, tp);
            }
            attached_nodes.push(test_id);
        }

        if !attached_nodes.is_empty() {
            engine.apply_draft(draft)?;
        }

        Ok(Self {
            preset,
            violations,
            started: Instant::now(),
            attached_nodes,
        })
    }

    pub fn violation_count(&self) -> u64 {
        self.violations.load(Ordering::Relaxed)
    }

    pub fn attached_nodes(&self) -> &[NodeId] {
        &self.attached_nodes
    }
}
