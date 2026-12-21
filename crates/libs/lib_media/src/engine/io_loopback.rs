//! Связка `CaptureSource` -> `AudioRunner` -> `PlaybackSink` для локального RT-цикла.

use rustc_hash::FxHashMap;
use vibraudio::core::Channels;

use super::bus::{NodeId, TopicId};
use super::capture::CaptureSource;
use super::frame::PcmFrame;
use super::kind::AudioPcmKind;
use super::node::{AudioPrepareCtx, Node};
use super::playback::PlaybackSink;
use super::route::RouteTable;
use super::runner::AudioRunner;

/// Исполнитель одного шага сквозного конвейера захвата, обработки и вывода.
pub struct AudioIoPipeline {
    pub runner: AudioRunner,
    sample_rate: u32,
    channels: Channels,
    frame_samples: usize,
}

impl AudioIoPipeline {
    pub fn new(
        runner: AudioRunner,
        sample_rate: u32,
        channels: Channels,
        frame_samples: usize,
    ) -> Self {
        Self {
            runner,
            sample_rate,
            channels,
            frame_samples,
        }
    }

    /// Предварительно готовит узлы под текущий формат потока (вызывать вне RT-тика).
    pub fn prepare_nodes<N: Node<AudioPcmKind>>(&self, nodes: &mut FxHashMap<NodeId, N>) {
        let ctx = AudioPrepareCtx {
            sample_rate: self.sample_rate,
            channels: self.channels,
            frame_samples: self.frame_samples,
        };
        for node in nodes.values_mut() {
            node.prepare(&ctx);
        }
    }

    /// Выполняет один шаг со слайсом входных сэмплов и выходным буфером `out`.
    #[allow(clippy::too_many_arguments)]
    pub fn step_slice<N: Node<AudioPcmKind>>(
        &mut self,
        route: &RouteTable,
        nodes: &mut FxHashMap<NodeId, N>,
        capture_topic: TopicId,
        capture: &mut CaptureSource,
        src: &[f32],
        output_topic: TopicId,
        playback: &mut PlaybackSink,
        out: &mut [f32],
    ) {
        let len = self.frame_samples;
        self.step_with(
            route,
            nodes,
            capture_topic,
            capture,
            len,
            |dst| {
                let n = dst.len().min(src.len());
                dst[..n].copy_from_slice(&src[..n]);
                if n < dst.len() {
                    dst[n..].fill(0.0);
                }
            },
            output_topic,
            playback,
            out,
        );
    }

    /// Выполняет один шаг с заполнением входного кадра через замыкание `fill`.
    #[allow(clippy::too_many_arguments)]
    pub fn step_with<N, F>(
        &mut self,
        route: &RouteTable,
        nodes: &mut FxHashMap<NodeId, N>,
        capture_topic: TopicId,
        capture: &mut CaptureSource,
        len: usize,
        fill: F,
        output_topic: TopicId,
        playback: &mut PlaybackSink,
        out: &mut [f32],
    ) where
        N: Node<AudioPcmKind>,
        F: FnOnce(&mut [f32]),
    {
        let mut ext_buf: [(TopicId, PcmFrame); 1];
        let ext_slice: &[(TopicId, PcmFrame)] = if let Some(frame) = capture.capture_with(len, fill)
        {
            ext_buf = [(capture_topic, frame)];
            &ext_buf
        } else {
            &[]
        };

        self.runner.tick(route, nodes, ext_slice);

        let rendered = self.runner.frame(route, output_topic);
        playback.render(rendered, out);
    }
}

#[cfg(test)]
mod tests {
    use lib_protocol::{Identity, Slot, Ssrc};
    use lib_utils::alloc::tracker::measure_allocs;
    use lib_utils::test::target_test;

    use super::*;
    use crate::engine::bus::Subscription;
    use crate::engine::frame::FramePool;
    use crate::engine::node::{AudioProcessCtx, NodeSpec, ParamId};
    use crate::engine::route::PortSpec;

    struct GainNode {
        gain: f32,
    }

    impl Node<AudioPcmKind> for GainNode {
        fn spec(&self) -> NodeSpec {
            NodeSpec {
                name: "gain",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            }
        }

        fn process(&mut self, _ctx: &AudioProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
            if let Some(inp) = inputs.first() {
                for (dst, &src) in out.iter_mut().zip(inp.samples.iter()) {
                    *dst = src * self.gain;
                }
            } else {
                out.fill(0.0);
            }
        }

        fn set_param(&mut self, _id: ParamId, value: f32) {
            self.gain = value;
        }
    }

    #[target_test]
    fn loopback_pipeline_processes_and_zero_allocs_after_prepare() {
        const SR: u32 = 48_000;
        const LEN: usize = 960;

        let cap_id = NodeId::from_u128(1);
        let gain_id = NodeId::from_u128(2);
        let t_cap = TopicId::from_u128(100);
        let t_out = TopicId::from_u128(200);

        let mut rt = RouteTable::new();
        rt.register_node_with_ports(cap_id, Some(t_cap), Some(PortSpec::PCM_PLAIN), &[]);
        rt.register_node_with_ports(
            gain_id,
            Some(t_out),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        rt.add_subscription(Subscription::audio(gain_id, t_cap));
        rt.validate().expect("route must be valid");

        let mut nodes = FxHashMap::default();
        nodes.insert(gain_id, GainNode { gain: 0.5 });

        let runner = AudioRunner::new(FramePool::new(4, LEN), SR, Channels::Mono, LEN, 8, 4);
        let mut pipeline = AudioIoPipeline::new(runner, SR, Channels::Mono, LEN);
        pipeline.prepare_nodes(&mut nodes);

        let mut capture = CaptureSource::new(
            FramePool::new(4, LEN),
            SR,
            Channels::Mono,
            Identity(Ssrc(1), Slot(0)),
        );
        let mut playback = PlaybackSink::new();
        let src = vec![0.8f32; LEN];
        let mut out = vec![0.0f32; LEN];

        // Прогрев одного шага.
        pipeline.step_slice(
            &rt,
            &mut nodes,
            t_cap,
            &mut capture,
            &src,
            t_out,
            &mut playback,
            &mut out,
        );
        assert!((out[0] - 0.4).abs() < f32::EPSILON);

        let (count, bytes) = measure_allocs(|| {
            for _ in 0..500 {
                pipeline.step_slice(
                    &rt,
                    &mut nodes,
                    t_cap,
                    &mut capture,
                    &src,
                    t_out,
                    &mut playback,
                    &mut out,
                );
            }
        });

        assert_eq!((count, bytes), (0, 0));
        assert_eq!(playback.underruns(), 0);
        assert_eq!(playback.rendered_frames(), 501);
    }

    #[target_test]
    fn loopback_pipeline_records_underrun_when_runner_pool_exhausted() {
        const SR: u32 = 48_000;
        const LEN: usize = 64;

        let cap_id = NodeId::from_u128(1);
        let gain_id = NodeId::from_u128(2);
        let t_cap = TopicId::from_u128(100);
        let t_out = TopicId::from_u128(200);

        let mut rt = RouteTable::new();
        rt.register_node_with_ports(cap_id, Some(t_cap), Some(PortSpec::PCM_PLAIN), &[]);
        rt.register_node_with_ports(
            gain_id,
            Some(t_out),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        rt.add_subscription(Subscription::audio(gain_id, t_cap));
        rt.validate().expect("route must be valid");

        let mut nodes = FxHashMap::default();
        nodes.insert(gain_id, GainNode { gain: 1.0 });

        // Пул раннера на 1 слот: удерживаем его во время шага, чтобы кадр в t_out не выделился.
        let mut runner_pool = FramePool::new(1, LEN);
        let held_runner_frame = runner_pool
            .produce_frame(LEN, SR, Channels::Mono, Identity(Ssrc(1), Slot(0)), |b| {
                b.fill(0.0)
            })
            .expect("initial runner slot");

        let runner = AudioRunner::new(runner_pool, SR, Channels::Mono, LEN, 8, 4);
        let mut pipeline = AudioIoPipeline::new(runner, SR, Channels::Mono, LEN);
        pipeline.prepare_nodes(&mut nodes);

        let mut capture = CaptureSource::new(
            FramePool::new(2, LEN),
            SR,
            Channels::Mono,
            Identity(Ssrc(1), Slot(0)),
        );
        let mut playback = PlaybackSink::new();
        let mut out = vec![1.0f32; LEN];

        pipeline.step_with(
            &rt,
            &mut nodes,
            t_cap,
            &mut capture,
            LEN,
            |b| b.fill(0.5),
            t_out,
            &mut playback,
            &mut out,
        );

        assert_eq!(playback.underruns(), 1);
        assert!(out.iter().all(|&x| x == 0.0));
        drop(held_runner_frame);
    }
}
