//! Итеративный узел с условием выхода для `AudioPcmKind`.
//!
//! Позволяет выполнять последовательность шагов / циклов с выходом по условию
//! внутри одного узла графа: 0 аллокаций на RT-тике и всего 1 слот `FramePool`
//! на весь цикл.

use vibraudio::core::Channels;

use crate::engine::{
    AudioPcmKind, AudioPrepareCtx, AudioProcessCtx, Node, NodeSpec, PcmFrame, PortSpec,
};

/// Шаг одной итерации: `(ctx, current_in, next_out, iter_index)`.
pub trait LoopStep: Send + 'static {
    fn step(&mut self, ctx: &AudioProcessCtx, input: &[f32], output: &mut [f32], iter: usize);
}

impl<F> LoopStep for F
where
    F: for<'a, 'b, 'c> FnMut(&'a AudioProcessCtx, &'b [f32], &'c mut [f32], usize) + Send + 'static,
{
    #[inline]
    fn step(&mut self, ctx: &AudioProcessCtx, input: &[f32], output: &mut [f32], iter: usize) {
        (self)(ctx, input, output, iter);
    }
}

/// Условие остановки цикла после итерации `iter` (`true` -> остановить и вернуть текущий буфер).
pub trait LoopStop: Send + 'static {
    fn should_stop(&mut self, buf: &[f32], iter: usize) -> bool;
}

impl<F> LoopStop for F
where
    F: for<'a> FnMut(&'a [f32], usize) -> bool + Send + 'static,
{
    #[inline]
    fn should_stop(&mut self, buf: &[f32], iter: usize) -> bool {
        (self)(buf, iter)
    }
}

/// Никогда не останавливать досрочно — отработать ровно `max_iters`.
pub struct RunAllIters;

impl LoopStop for RunAllIters {
    #[inline]
    fn should_stop(&mut self, _buf: &[f32], _iter: usize) -> bool {
        false
    }
}

/// Узел, прогоняющий входной кадр через `max_iters` шагов `Step` с проверкой `Stop`.
pub struct LoopNode<S: LoopStep, C: LoopStop = RunAllIters> {
    name: &'static str,
    step: S,
    stop: C,
    max_iters: usize,
    latency_frames: u32,
    front: Box<[f32]>,
    back: Box<[f32]>,
    frame_samples: usize,
}

impl<S: LoopStep> LoopNode<S, RunAllIters> {
    pub fn new(name: &'static str, step: S, max_iters: usize) -> Self {
        Self::with_stop(name, step, RunAllIters, max_iters)
    }
}

impl<S: LoopStep, C: LoopStop> LoopNode<S, C> {
    pub fn with_stop(name: &'static str, step: S, stop: C, max_iters: usize) -> Self {
        Self {
            name,
            step,
            stop,
            max_iters,
            latency_frames: 0,
            front: Box::new([]),
            back: Box::new([]),
            frame_samples: 0,
        }
    }

    pub fn with_latency(mut self, frames: u32) -> Self {
        self.latency_frames = frames;
        self
    }

    fn ensure_scratch(&mut self, len: usize) {
        if self.front.len() != len {
            self.front = vec![0.0f32; len].into_boxed_slice();
        }
        if self.back.len() != len {
            self.back = vec![0.0f32; len].into_boxed_slice();
        }
        self.frame_samples = len;
    }
}

impl<S: LoopStep, C: LoopStop> Node<AudioPcmKind> for LoopNode<S, C> {
    fn spec(&self) -> NodeSpec {
        NodeSpec {
            name: self.name,
            inputs: &[PortSpec::PCM_PLAIN],
            output: Some(PortSpec::PCM_PLAIN),
            latency_frames: self.latency_frames,
        }
    }

    fn prepare(&mut self, ctx: &AudioPrepareCtx) {
        // `frame_samples` уже включает каналы (интерлив), см. `AudioPrepareCtx`.
        // Прежнее умножение на число каналов давало scratch в 2 раза больше кадра у stereo,
        // из-за чего первый `process` перевыделял буферы на RT-потоке.
        self.ensure_scratch(ctx.frame_samples);
    }

    fn process(&mut self, ctx: &AudioProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
        if out.is_empty() {
            return;
        }
        self.ensure_scratch(out.len());

        // Загружаем исходный кадр в `front` (или тишину, если входов нет).
        if let Some(inp) = inputs.first() {
            let n = inp.samples.len().min(self.front.len());
            self.front[..n].copy_from_slice(&inp.samples[..n]);
            if n < self.front.len() {
                self.front[n..].fill(0.0);
            }
        } else {
            self.front.fill(0.0);
        }

        for iter in 0..self.max_iters {
            self.step.step(ctx, &self.front, &mut self.back, iter);
            std::mem::swap(&mut self.front, &mut self.back);

            if self.stop.should_stop(&self.front, iter) {
                break;
            }
        }

        let copy_len = self.front.len().min(out.len());
        out[..copy_len].copy_from_slice(&self.front[..copy_len]);
        if copy_len < out.len() {
            out[copy_len..].fill(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{PcmFrame, frame::FramePool};
    use lib_protocol::{Identity, Slot, Ssrc};
    use lib_utils::{alloc::tracker::measure_allocs, test::target_test};

    fn make_frame(pool: &mut FramePool, len: usize, val: f32) -> PcmFrame {
        pool.produce_frame(
            len,
            48_000,
            Channels::Mono,
            Identity(Ssrc(1), Slot(0)),
            |buf| buf.fill(val),
        )
        .expect("pool slot should be free")
    }

    fn make_ctx(seq: u32, timestamp: u64) -> AudioProcessCtx {
        AudioProcessCtx {
            sample_rate: 48_000,
            channels: Channels::Mono,
            timestamp,
            seq,
            out_identity: Identity(Ssrc(1), Slot(0)),
        }
    }

    #[target_test]
    fn loop_node_sets_all_960_samples_to_one() {
        const LEN: usize = 960;

        let mut pool = FramePool::new(2, LEN);
        let input = make_frame(&mut pool, LEN, 0.0);

        let mut node = LoopNode::new(
            "set_960_indices",
            |_ctx: &AudioProcessCtx, inp: &[f32], out: &mut [f32], iter: usize| {
                out.copy_from_slice(inp);
                if iter < out.len() {
                    out[iter] = 1.0;
                }
            },
            LEN,
        );

        node.prepare(&AudioPrepareCtx {
            sample_rate: 48_000,
            channels: Channels::Mono,
            frame_samples: LEN,
        });

        let mut out = vec![0.0f32; LEN];
        node.process(&make_ctx(0, 0), &[input], &mut out);

        assert!(
            out.iter().all(|&v| v == 1.0),
            "expected all 960 samples to be 1.0"
        );
    }

    #[target_test]
    fn loop_node_stops_early_on_condition() {
        const LEN: usize = 64;

        let mut pool = FramePool::new(2, LEN);
        let input = make_frame(&mut pool, LEN, 1.0);

        let mut node = LoopNode::with_stop(
            "halve_until_threshold",
            |_ctx: &AudioProcessCtx, inp: &[f32], out: &mut [f32], _iter: usize| {
                for (dst, &src) in out.iter_mut().zip(inp.iter()) {
                    *dst = src * 0.5;
                }
            },
            |buf: &[f32], _iter: usize| buf.iter().all(|&x| x <= 0.125),
            100,
        );

        node.prepare(&AudioPrepareCtx {
            sample_rate: 48_000,
            channels: Channels::Mono,
            frame_samples: LEN,
        });

        let mut out = vec![99.0f32; LEN];
        node.process(&make_ctx(0, 0), &[input], &mut out);

        // 1.0 -> 0.5 -> 0.25 -> 0.125 (остановка на 3-й итерации, iter == 2).
        assert!(out.iter().all(|&v| (v - 0.125).abs() < f32::EPSILON));
    }

    #[target_test]
    fn loop_node_process_zero_allocs_after_prepare() {
        const LEN: usize = 960;

        let mut pool = FramePool::new(2, LEN);
        let input = make_frame(&mut pool, LEN, 0.25);

        let mut node = LoopNode::new(
            "gain_iter",
            |_ctx: &AudioProcessCtx, inp: &[f32], out: &mut [f32], _iter: usize| {
                for (dst, &src) in out.iter_mut().zip(inp.iter()) {
                    *dst = src * 0.99;
                }
            },
            32,
        );

        node.prepare(&AudioPrepareCtx {
            sample_rate: 48_000,
            channels: Channels::Mono,
            frame_samples: LEN,
        });

        let mut out = vec![0.0f32; LEN];
        let ctx = make_ctx(1, 960);

        let (count, bytes) = measure_allocs(|| {
            for _ in 0..500 {
                node.process(&ctx, std::slice::from_ref(&input), &mut out);
            }
        });

        assert_eq!(
            (count, bytes),
            (0, 0),
            "LoopNode::process must not allocate after prepare"
        );
    }

    #[target_test]
    fn stereo_prepare_sizes_scratch_to_one_frame_and_process_never_reallocates() {
        const LEN: usize = 960 * 2; // 20 мс стерео: frame_samples уже включает каналы

        let mut pool = FramePool::new(2, LEN);
        let input = make_frame(&mut pool, LEN, 0.25);
        let mut node = LoopNode::new(
            "stereo_gain",
            |_ctx: &AudioProcessCtx, inp: &[f32], out: &mut [f32], _iter: usize| {
                out.copy_from_slice(inp);
            },
            2,
        );
        node.prepare(&AudioPrepareCtx {
            sample_rate: 48_000,
            channels: Channels::Stereo,
            frame_samples: LEN,
        });

        let mut out = vec![0.0f32; LEN];
        let ctx = make_ctx(1, 960);
        let (count, bytes) = measure_allocs(|| {
            for _ in 0..100 {
                node.process(&ctx, std::slice::from_ref(&input), &mut out);
            }
        });
        assert_eq!(
            (count, bytes),
            (0, 0),
            "первый process не должен аллоцировать"
        );
    }
}
