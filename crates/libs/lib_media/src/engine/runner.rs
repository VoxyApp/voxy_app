//! RT-раннер графа для `AudioEngine<N>`.
//!
//! Исполняет узлы строго в предрасчитанном порядке `RouteTable::exec_order`,
//! собирая входы из буфера кадра текущего тика и раскладывая выходы по топикам.

use lib_protocol::{Identity, Slot, Ssrc};
use rustc_hash::FxHashMap;
use vibraudio::core::Channels;

use crate::engine::ParamReceiver;

use super::bus::{NodeId, TopicId};
use super::frame::{FramePool, PcmFrame};
use super::kind::AudioPcmKind;
use super::node::{AudioProcessCtx, Node};
use super::route::RouteTable;

/// Состояние одного RT-раннера для `AudioPcmKind`.
pub struct AudioRunner {
    pool: FramePool,
    sample_rate: u32,
    channels: Channels,
    frame_samples: usize,
    seq: u32,
    timestamp: u64,
    /// Переиспользуемый буфер выходных кадров текущего тика (очищается без деаллокации).
    topic_frames: FxHashMap<TopicId, PcmFrame>,
    /// Переиспользуемый список входов для одного узла (очищается без деаллокации).
    inputs_buf: Vec<PcmFrame>,
    /// Неблокирующий SPSC-приёмник команд параметров.
    param_rx: Option<ParamReceiver>,
}

impl AudioRunner {
    pub fn new(
        pool: FramePool,
        sample_rate: u32,
        channels: Channels,
        frame_samples: usize,
        max_topics: usize,
        max_inputs_per_node: usize,
    ) -> Self {
        Self {
            pool,
            sample_rate,
            channels,
            frame_samples,
            seq: 0,
            timestamp: 0,
            topic_frames: FxHashMap::with_capacity_and_hasher(max_topics, Default::default()),
            inputs_buf: Vec::with_capacity(max_inputs_per_node),
            param_rx: None,
        }
    }

    /// Подключает SPSC-очередь команд параметров к раннеру.
    pub fn with_param_receiver(mut self, param_rx: ParamReceiver) -> Self {
        self.param_rx = Some(param_rx);
        self
    }

    /// Один RT-тик по текущему снимку `route`.
    ///
    /// `external_inputs` — кадры от источников вне графа (например, `CaptureSource` или сеть).
    /// Для каждого узла из `route.exec_order` собираются готовые входные кадры,
    /// выделяется слот в `FramePool` и вызывается `Node::process`.
    pub fn tick<N: Node<AudioPcmKind>>(
        &mut self,
        route: &RouteTable,
        nodes: &mut FxHashMap<NodeId, N>,
        external_inputs: &[(TopicId, PcmFrame)],
    ) {
        if let Some(rx) = &self.param_rx {
            rx.drain_into(nodes);
        }

        self.topic_frames.clear();
        for (topic, frame) in external_inputs {
            self.topic_frames.insert(*topic, frame.clone());
        }

        let seq = self.seq;
        let timestamp = self.timestamp;

        for &node_id in &route.exec_order {
            let Some(node) = nodes.get_mut(&node_id) else {
                continue;
            };

            // 1. Собираем входы из `route.subs_of[node_id]` (только уже готовые в этом тике).
            self.inputs_buf.clear();
            if let Some(in_topics) = route.subs_of.get(&node_id) {
                for topic in in_topics {
                    if let Some(frame) = self.topic_frames.get(topic) {
                        self.inputs_buf.push(frame.clone());
                    }
                }
            }

            let ctx = AudioProcessCtx {
                sample_rate: self.sample_rate,
                channels: self.channels,
                timestamp,
                seq,
                out_identity: Identity::default(),
            };

            // 2. Если у узла есть выходной топик (`route.topic_of`) — берём слот из FramePool.
            if let Some(&out_topic) = route.topic_of.get(&node_id) {
                let inputs = &self.inputs_buf;
                let Some(mut frame) = self.pool.produce_frame(
                    self.frame_samples,
                    self.sample_rate,
                    self.channels,
                    ctx.out_identity,
                    |out| node.process(&ctx, inputs, out),
                ) else {
                    continue; // пул временно исчерпан — пропускаем без аллокации
                };
                frame.timestamp = timestamp;
                frame.seq = seq;
                self.topic_frames.insert(out_topic, frame);
            } else {
                // Sink-узел (выхода нет): передаём пустой срез.
                node.process(&ctx, &self.inputs_buf, &mut []);
            }
        }

        self.seq = self.seq.wrapping_add(1);
        self.timestamp = self.timestamp.wrapping_add(self.frame_samples as u64);
    }

    /// Возвращает кадр, опубликованный в `topic` на последнем тике.
    #[inline]
    pub fn frame(&self, topic: TopicId) -> Option<&PcmFrame> {
        self.topic_frames.get(&topic)
    }
}

#[cfg(test)]
mod tests {
    use lib_utils::alloc::tracker::measure_allocs;

    use super::*;
    use crate::engine::bus::Subscription;
    use crate::engine::node::{NodeSpec, ParamId};
    use crate::engine::route::PortSpec;

    enum TestNode {
        Gain { factor: f32 },
        Sink { last_sample: f32 },
    }

    impl Node<AudioPcmKind> for TestNode {
        fn spec(&self) -> NodeSpec {
            match self {
                TestNode::Gain { .. } => NodeSpec {
                    name: "gain",
                    inputs: &[PortSpec::PCM_PLAIN],
                    output: Some(PortSpec::PCM_PLAIN),
                    latency_frames: 0,
                },
                TestNode::Sink { .. } => NodeSpec {
                    name: "sink",
                    inputs: &[PortSpec::PCM_PLAIN],
                    output: None,
                    latency_frames: 0,
                },
            }
        }

        fn process(&mut self, _ctx: &AudioProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
            match self {
                TestNode::Gain { factor } => {
                    if let Some(inp) = inputs.first() {
                        for (dst, &src) in out.iter_mut().zip(inp.samples.iter()) {
                            *dst = src * *factor;
                        }
                    } else {
                        out.fill(0.0);
                    }
                }
                TestNode::Sink { last_sample } => {
                    if let Some(inp) = inputs.first() {
                        *last_sample = inp.samples.first().copied().unwrap_or(0.0);
                    }
                }
            }
        }

        fn set_param(&mut self, _id: ParamId, value: f32) {
            if let TestNode::Gain { factor } = self {
                *factor = value;
            }
        }
    }

    #[test]
    fn tick_processes_chain_with_zero_allocs() {
        const SR: u32 = 48_000;
        const FRAME_LEN: usize = 960;

        let ext_id = NodeId::from_u128(1);
        let gain_id = NodeId::from_u128(2);
        let sink_id = NodeId::from_u128(3);
        let t_ext = TopicId::from_u128(10);
        let t_gain = TopicId::from_u128(20);

        let mut rt = RouteTable::new();
        rt.register_node_with_ports(ext_id, Some(t_ext), Some(PortSpec::PCM_PLAIN), &[]);
        rt.register_node_with_ports(
            gain_id,
            Some(t_gain),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        rt.register_node_with_ports(sink_id, None, None, &[PortSpec::PCM_PLAIN]);
        rt.add_subscription(Subscription::audio(gain_id, t_ext));
        rt.add_subscription(Subscription::audio(sink_id, t_gain));
        rt.validate().expect("route must be valid");

        let mut nodes = FxHashMap::default();
        nodes.insert(gain_id, TestNode::Gain { factor: 2.0 });
        nodes.insert(sink_id, TestNode::Sink { last_sample: 0.0 });

        let mut input_pool = FramePool::new(2, FRAME_LEN);
        let runner_pool = FramePool::new(4, FRAME_LEN);
        let mut runner = AudioRunner::new(runner_pool, SR, Channels::Mono, FRAME_LEN, 8, 4);

        let input_frame = input_pool
            .produce_frame(FRAME_LEN, SR, Channels::Mono, Identity::default(), |buf| {
                buf.fill(0.25)
            })
            .expect("input slot");
        let ext_inputs = [(t_ext, input_frame)];

        // Прогрев одного тика (на случай ленивой инициализации внутренних структур).
        runner.tick(&rt, &mut nodes, &ext_inputs);

        let (count, bytes) = measure_allocs(|| {
            for _ in 0..1_000 {
                runner.tick(&rt, &mut nodes, &ext_inputs);
            }
        });

        assert_eq!(
            (count, bytes),
            (0, 0),
            "AudioRunner::tick must not allocate"
        );
        match nodes.get(&sink_id) {
            Some(TestNode::Sink { last_sample }) => assert_eq!(*last_sample, 0.5),
            _ => panic!("sink node missing"),
        }
    }
}
