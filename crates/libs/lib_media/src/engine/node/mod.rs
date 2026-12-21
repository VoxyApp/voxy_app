//! Контракт узла графа ([`Node`]), его спецификации ([`NodeSpec`]) и контекстов исполнения.

mod loop_node;

use lib_protocol::Identity;
use vibraudio::core::Channels;

use super::kind::EngineKind;
use super::route::PortSpec;

pub use loop_node::{LoopNode, LoopStep, LoopStop, RunAllIters};

/// Идентификатор параметра узла (громкость, порог и т.д.).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParamId(pub u16);

/// Статические характеристики узла, известные при сборке и валидации графа.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeSpec {
    /// Человекочитаемое имя узла для логов и отладки.
    pub name: &'static str,
    /// Типы входных портов, которые принимает узел (пусто — источник).
    pub inputs: &'static [PortSpec],
    /// Тип выходного порта (`None` — приёмник / sink).
    pub output: Option<PortSpec>,
    /// Алгоритмическая задержка узла в кадрах (для компенсации PDC / AEC).
    pub latency_frames: u32,
}

/// Контекст подготовки аудио-узла (вызывается на control-потоке, аллокации разрешены).
#[derive(Debug, Clone, Copy)]
pub struct AudioPrepareCtx {
    /// Рабочая частота дискретизации (Гц).
    pub sample_rate: u32,
    /// Конфигурация каналов.
    pub channels: Channels,
    /// Размер одного кадра в сэмплах **всего** (интерлив: кадры × каналы), как у `FramePool`.
    pub frame_samples: usize,
}

/// Контекст обработки одного аудиокадра (вызывается на RT-пути, без аллокаций).
#[derive(Debug, Clone, Copy)]
pub struct AudioProcessCtx {
    /// Частота дискретизации кадра (Гц).
    pub sample_rate: u32,
    /// Конфигурация каналов кадра.
    pub channels: Channels,
    /// Временная метка в сэмплах.
    pub timestamp: u64,
    /// Порядковый номер кадра.
    pub seq: u32,
    /// Выходной `Identity` узла — проставляется движком **до** вызова [`Node::process`].
    pub out_identity: Identity,
}

/// Обратно совместимые алиасы для аудио-домена.
pub type PrepareCtx = AudioPrepareCtx;
pub type ProcessCtx = AudioProcessCtx;

/// Базовый трейт любого узла графа `lib_media::engine` для конкретного домена `K: EngineKind`.
pub trait Node<K: EngineKind>: Send + 'static {
    /// Возвращает статическую спецификацию узла (имя, входы, выход, задержка).
    fn spec(&self) -> NodeSpec;

    /// Выделение внутренних буферов (delay line, state кодека и т.п.) вне RT.
    fn prepare(&mut self, _ctx: &K::PrepareCtx) {}

    /// Обработка одного кадра. Для RT-доменов должна быть без аллокаций и блокировок.
    fn process(&mut self, ctx: &K::ProcessCtx, inputs: &[K::Frame], out: &mut K::Output);

    /// Обновление параметра (вызывается движком после получения команды по SPSC).
    fn set_param(&mut self, _id: ParamId, _value: f32) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::frame::{FramePool, PcmFrame};
    use crate::engine::kind::AudioPcmKind;
    use lib_protocol::{Slot, Ssrc};
    use lib_utils::test::target_test;
    use rustc_hash::FxHashMap;

    const PARAM_GAIN: ParamId = ParamId(0);

    struct GainNode {
        factor: f32,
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

        fn process(&mut self, _ctx: &ProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
            let Some(inp) = inputs.first() else {
                out.fill(0.0);
                return;
            };
            let n = out.len().min(inp.samples.len());
            for i in 0..n {
                out[i] = inp.samples[i] * self.factor;
            }
            if n < out.len() {
                out[n..].fill(0.0);
            }
        }

        fn set_param(&mut self, id: ParamId, value: f32) {
            if id == PARAM_GAIN {
                self.factor = value;
            }
        }
    }

    struct MixNode {
        gains: FxHashMap<Identity, f32>,
    }

    impl Node<AudioPcmKind> for MixNode {
        fn spec(&self) -> NodeSpec {
            NodeSpec {
                name: "mix",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            }
        }

        fn process(&mut self, _ctx: &ProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
            out.fill(0.0);
            for frame in inputs {
                let vol = self.gains.get(&frame.identity).copied().unwrap_or(1.0);
                let n = out.len().min(frame.samples.len());
                for i in 0..n {
                    out[i] += frame.samples[i] * vol;
                }
            }
            for s in out.iter_mut() {
                *s = s.clamp(-1.0, 1.0);
            }
        }
    }

    #[target_test]
    fn gain_node_scales_and_preserves_out_identity() {
        let mut pool = FramePool::new(4, 4);
        let in_id = Identity(Ssrc(1), Slot(0));
        let out_id = Identity(Ssrc(2), Slot(0));

        let input = pool
            .produce_frame(4, 48_000, Channels::Mono, in_id, |buf| {
                buf.copy_from_slice(&[0.25, -0.5, 0.5, 1.0]);
            })
            .unwrap();

        let mut node = GainNode { factor: 0.5 };
        node.set_param(PARAM_GAIN, 0.5);

        let ctx = ProcessCtx {
            sample_rate: 48_000,
            channels: Channels::Mono,
            timestamp: 960,
            seq: 1,
            out_identity: out_id,
        };

        let out_frame = pool
            .produce_frame(4, ctx.sample_rate, ctx.channels, ctx.out_identity, |out| {
                node.process(&ctx, &[input], out);
            })
            .unwrap();

        assert_eq!(out_frame.identity, out_id);
        assert_eq!(&out_frame.samples[..], &[0.125, -0.25, 0.25, 0.5]);
    }

    #[target_test]
    fn mix_node_sums_partial_inputs_and_limits() {
        let mut pool = FramePool::new(4, 4);
        let id_a = Identity(Ssrc(10), Slot(0));
        let id_b = Identity(Ssrc(20), Slot(0));
        let mix_id = Identity(Ssrc(99), Slot(0));

        let frame_a = pool
            .produce_frame(4, 48_000, Channels::Mono, id_a, |buf| {
                buf.fill(0.8);
            })
            .unwrap();
        let frame_b = pool
            .produce_frame(4, 48_000, Channels::Mono, id_b, |buf| {
                buf.fill(0.9);
            })
            .unwrap();

        let mut gains = FxHashMap::default();
        gains.insert(id_a, 1.0);
        gains.insert(id_b, 0.5);
        let mut mix = MixNode { gains };

        let ctx = ProcessCtx {
            sample_rate: 48_000,
            channels: Channels::Mono,
            timestamp: 0,
            seq: 0,
            out_identity: mix_id,
        };

        let out_frame = pool
            .produce_frame(4, ctx.sample_rate, ctx.channels, ctx.out_identity, |out| {
                mix.process(&ctx, &[frame_a, frame_b], out);
            })
            .unwrap();

        assert_eq!(out_frame.identity, mix_id);
        assert_eq!(&out_frame.samples[..], &[1.0, 1.0, 1.0, 1.0]);
    }
}
