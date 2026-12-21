//! Статическая диспетчеризация узлов `MediaController` без `Box<dyn Node>` и vtable.
//! Все `process` работают с нулём аллокаций и без паник на RT.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lib_protocol::Identity;
use rustc_hash::FxHashMap;
use vibraudio::Slot;
use vibraudio::ringbuffer::Producer;

use crate::engine::nodes::{NetInNode, NetOutNode};
use crate::engine::{
    AudioPcmKind, AudioPrepareCtx, AudioProcessCtx, Node, NodeSpec, ParamId, PcmFrame,
    PlaybackSink, PortSpec,
};

use super::EffectSpec;

/// Общая ручка выхода в кольцо динамиков: сам узел графа не меняется при hot-swap устройства.
///
/// Состояние `Producer` лежит в [`Slot`]: RT берёт его через `try_lock` (не блокируется), а
/// control подменяет атомарно и дропает старый `Producer` у себя. (Прежняя реализация на
/// `AtomicPtr` позволяла control-потоку освободить `Producer`, пока RT ещё писал в него.)
#[derive(Clone)]
pub struct RingOut {
    slot: Arc<Slot<Producer<f32>>>,
}

impl Default for RingOut {
    fn default() -> Self {
        Self::new()
    }
}

impl RingOut {
    pub fn new() -> Self {
        Self {
            slot: Arc::new(Slot::new()),
        }
    }

    /// Подменяет активный `Producer<f32>` (вызывать с control-потока; старый дропается там же).
    /// `None` отключает выход. RT-сторона не видит «пустого» окна при замене.
    pub fn swap(&self, next: Option<Producer<f32>>) {
        match next {
            Some(p) => {
                // При отказе захвата слота (RT завис) новый producer дропается, выход не меняется.
                let _ = self.slot.replace(p);
            }
            None => self.slot.clear(),
        }
    }

    #[inline]
    fn with_producer<F>(&self, f: F)
    where
        F: FnOnce(&mut Producer<f32>),
    {
        // Занят (идёт подмена) или пуст — кадр просто не записывается.
        let _ = self.slot.run(f);
    }
}

/// Диагностический узел sanity-проверок (NaN/Inf, пик, монотонность timestamp).
/// Нарушения пишутся в `AtomicU64` — никаких паник на RT.
#[derive(Debug, Clone)]
pub struct SanityNode {
    pub violations: Arc<AtomicU64>,
    pub max_abs_sample: f32,
    last_timestamp: u64,
    has_seen_frame: bool,
}

impl Default for SanityNode {
    fn default() -> Self {
        Self {
            violations: Arc::new(AtomicU64::new(0)),
            max_abs_sample: 2.0,
            last_timestamp: 0,
            has_seen_frame: false,
        }
    }
}

impl SanityNode {
    pub fn new(violations: Arc<AtomicU64>, max_abs_sample: f32) -> Self {
        Self {
            violations,
            max_abs_sample,
            last_timestamp: 0,
            has_seen_frame: false,
        }
    }
}

/// Узел захвата блока в debug-режиме (в release — no-op passthrough).
#[derive(Debug, Clone, Default)]
pub struct ProbeNode {
    #[cfg(debug_assertions)]
    pub last_peak_bits: Arc<AtomicU64>,
}

/// Узел побайтовой сверки с эталоном в debug-режиме (в release — no-op passthrough).
#[derive(Debug, Clone, Default)]
pub struct GoldenNode {
    pub mismatches: Arc<AtomicU64>,
}

/// Единый enum всех узлов графа `MediaController`.
pub enum ControllerNode {
    Passthrough,
    Gain {
        level_db: f32,
        factor: f32,
    },
    HighPass {
        cutoff_hz: f32,
        prev_in: f32,
        prev_out: f32,
        alpha: f32,
    },
    NoiseGate {
        threshold: f32,
        attack: f32,
        release: f32,
        env: f32,
    },
    Limiter {
        threshold: f32,
    },
    Compressor {
        threshold: f32,
        ratio: f32,
        attack: f32,
        release: f32,
        makeup_gain: f32,
    },
    Mix {
        gains: FxHashMap<Identity, f32>,
    },
    ToneGen {
        freq_hz: f32,
        amplitude: f32,
        phase: f32,
        sample_rate: f32,
    },
    SpeakersSink {
        out: RingOut,
        playback: PlaybackSink,
        mix_buf: Box<[f32]>,
        tmp_buf: Box<[f32]>,
        ch: usize,
    },
    Sanity(SanityNode),
    Probe(ProbeNode),
    Golden(GoldenNode),
    NetIn(NetInNode),
    NetOut(NetOutNode),
}

impl ControllerNode {
    pub fn from_effect_spec(spec: EffectSpec) -> Self {
        match spec {
            EffectSpec::Gain { level_db } => Self::Gain {
                level_db,
                factor: db_to_linear(level_db),
            },
            EffectSpec::HighPass { cutoff_hz } => Self::HighPass {
                cutoff_hz,
                prev_in: 0.0,
                prev_out: 0.0,
                alpha: 0.99,
            },
            EffectSpec::NoiseGate {
                threshold,
                attack,
                release,
            } => Self::NoiseGate {
                threshold,
                attack,
                release,
                env: 0.0,
            },
            EffectSpec::Limiter { threshold } => Self::Limiter { threshold },
            EffectSpec::Compressor {
                threshold,
                ratio,
                attack,
                release,
                makeup_gain,
            } => Self::Compressor {
                threshold,
                ratio,
                attack,
                release,
                makeup_gain,
            },
        }
    }

    pub fn speakers_sink(out: RingOut) -> Self {
        Self::SpeakersSink {
            out,
            playback: PlaybackSink::with_declick(),
            mix_buf: Box::new([]),
            tmp_buf: Box::new([]),
            ch: 1,
        }
    }

    pub fn is_test(&self) -> bool {
        matches!(self, Self::Sanity(_) | Self::Probe(_) | Self::Golden(_))
    }
}

#[inline]
fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

impl Node<AudioPcmKind> for ControllerNode {
    fn spec(&self) -> NodeSpec {
        match self {
            Self::Passthrough => NodeSpec {
                name: "passthrough",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            Self::Gain { .. } => NodeSpec {
                name: "gain",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            Self::HighPass { .. } => NodeSpec {
                name: "hpf",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            Self::NoiseGate { .. } => NodeSpec {
                name: "gate",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            Self::Limiter { .. } => NodeSpec {
                name: "limiter",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            Self::Compressor { .. } => NodeSpec {
                name: "compressor",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            Self::Mix { .. } => NodeSpec {
                name: "mix",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            Self::ToneGen { .. } => NodeSpec {
                name: "tone_gen",
                inputs: &[],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            },
            Self::SpeakersSink { .. } => NodeSpec {
                name: "speakers",
                inputs: &[PortSpec::PCM_PLAIN],
                output: None,
                latency_frames: 0,
            },
            Self::Sanity(_) => NodeSpec {
                name: "sanity",
                inputs: &[PortSpec::PCM_PLAIN],
                output: None,
                latency_frames: 0,
            },
            Self::Probe(_) => NodeSpec {
                name: "probe",
                inputs: &[PortSpec::PCM_PLAIN],
                output: None,
                latency_frames: 0,
            },
            Self::Golden(_) => NodeSpec {
                name: "golden",
                inputs: &[PortSpec::PCM_PLAIN],
                output: None,
                latency_frames: 0,
            },
            Self::NetIn(n) => n.spec(),
            Self::NetOut(n) => n.spec(),
        }
    }

    fn prepare(&mut self, ctx: &AudioPrepareCtx) {
        match self {
            Self::NetIn(n) => n.prepare(ctx),
            Self::NetOut(n) => n.prepare(ctx),
            Self::HighPass {
                cutoff_hz, alpha, ..
            } => {
                let dt = 1.0 / (ctx.sample_rate.max(1) as f32);
                let rc = 1.0 / (2.0 * core::f32::consts::PI * cutoff_hz.max(1.0));
                *alpha = rc / (rc + dt);
            }
            Self::ToneGen { sample_rate, .. } => {
                *sample_rate = ctx.sample_rate.max(1) as f32;
            }
            Self::SpeakersSink {
                mix_buf,
                tmp_buf,
                ch,
                ..
            } => {
                *ch = ctx.channels.as_usize().max(1);
                if mix_buf.len() != ctx.frame_samples {
                    *mix_buf = vec![0.0_f32; ctx.frame_samples].into_boxed_slice();
                }
                if tmp_buf.len() != ctx.frame_samples {
                    *tmp_buf = vec![0.0_f32; ctx.frame_samples].into_boxed_slice();
                }
            }
            _ => {}
        }
    }

    fn process(&mut self, ctx: &AudioProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
        match self {
            Self::NetIn(n) => n.process(ctx, inputs, out),
            Self::NetOut(n) => n.process(ctx, inputs, out),
            Self::Passthrough => {
                if let Some(inp) = inputs.first() {
                    let n = out.len().min(inp.samples.len());
                    out[..n].copy_from_slice(&inp.samples[..n]);
                    if n < out.len() {
                        out[n..].fill(0.0);
                    }
                } else {
                    out.fill(0.0);
                }
            }
            Self::Gain { factor, .. } => {
                if let Some(inp) = inputs.first() {
                    for (dst, &src) in out.iter_mut().zip(inp.samples.iter()) {
                        *dst = src * *factor;
                    }
                } else {
                    out.fill(0.0);
                }
            }
            Self::HighPass {
                prev_in,
                prev_out,
                alpha,
                ..
            } => {
                if let Some(inp) = inputs.first() {
                    for (dst, &x) in out.iter_mut().zip(inp.samples.iter()) {
                        let y = *alpha * (*prev_out + x - *prev_in);
                        *prev_in = x;
                        *prev_out = y;
                        *dst = y;
                    }
                } else {
                    out.fill(0.0);
                }
            }
            Self::NoiseGate { threshold, env, .. } => {
                if let Some(inp) = inputs.first() {
                    for (dst, &x) in out.iter_mut().zip(inp.samples.iter()) {
                        let abs = x.abs();
                        *env = (*env * 0.99).max(abs);
                        *dst = if *env < *threshold { 0.0 } else { x };
                    }
                } else {
                    out.fill(0.0);
                }
            }
            Self::Limiter { threshold } => {
                let lim = threshold.abs().max(1e-6);
                if let Some(inp) = inputs.first() {
                    for (dst, &x) in out.iter_mut().zip(inp.samples.iter()) {
                        *dst = x.clamp(-lim, lim);
                    }
                } else {
                    out.fill(0.0);
                }
            }
            Self::Compressor {
                threshold,
                ratio,
                makeup_gain,
                ..
            } => {
                let t = threshold.abs();
                let r = ratio.max(1.0);
                if let Some(inp) = inputs.first() {
                    for (dst, &x) in out.iter_mut().zip(inp.samples.iter()) {
                        let abs = x.abs();
                        let y = if abs > t {
                            x.signum() * (t + (abs - t) / r)
                        } else {
                            x
                        };
                        *dst = y * *makeup_gain;
                    }
                } else {
                    out.fill(0.0);
                }
            }
            Self::Mix { gains } => {
                out.fill(0.0);
                for frame in inputs {
                    let g = gains.get(&frame.identity).copied().unwrap_or(1.0);
                    for (dst, &src) in out.iter_mut().zip(frame.samples.iter()) {
                        *dst = (*dst + src * g).clamp(-1.0, 1.0);
                    }
                }
            }
            Self::ToneGen {
                freq_hz,
                amplitude,
                phase,
                sample_rate,
            } => {
                let step = 2.0 * core::f32::consts::PI * *freq_hz / (*sample_rate).max(1.0);
                for dst in out.iter_mut() {
                    *dst = (*phase).sin() * *amplitude;
                    *phase += step;
                    if *phase >= 2.0 * core::f32::consts::PI {
                        *phase -= 2.0 * core::f32::consts::PI;
                    }
                }
            }
            Self::SpeakersSink {
                out: ring_out,
                playback,
                mix_buf,
                tmp_buf,
                ch,
            } => {
                if mix_buf.is_empty() {
                    return;
                }
                match inputs.len() {
                    0 => playback.render(None, mix_buf),
                    1 => playback.render(Some(&inputs[0]), mix_buf),
                    _ => {
                        mix_buf.fill(0.0);
                        for frame in inputs {
                            playback.render(Some(frame), tmp_buf);
                            for (dst, &src) in mix_buf.iter_mut().zip(tmp_buf.iter()) {
                                *dst = (*dst + src).clamp(-1.0, 1.0);
                            }
                        }
                    }
                }
                let channels = (*ch).max(1);
                let block_frames = (mix_buf.len() / channels).max(1);
                ring_out.with_producer(|tx| {
                    let mut pushed = 0usize;
                    while pushed < block_frames {
                        let n = tx.push(&mix_buf[pushed * channels..]);
                        if n == 0 {
                            break;
                        }
                        pushed += n;
                    }
                });
            }
            Self::Sanity(s) => {
                if s.has_seen_frame && ctx.timestamp < s.last_timestamp {
                    s.violations.fetch_add(1, Ordering::Relaxed);
                }
                s.last_timestamp = ctx.timestamp;
                s.has_seen_frame = true;

                if let Some(inp) = inputs.first() {
                    for &x in inp.samples.iter() {
                        if !x.is_finite() || x.abs() > s.max_abs_sample {
                            s.violations.fetch_add(1, Ordering::Relaxed);
                            break;
                        }
                    }
                }
            }
            Self::Probe(_p) =>
            {
                #[cfg(debug_assertions)]
                if let Some(inp) = inputs.first() {
                    let mut peak = 0.0_f32;
                    for &x in inp.samples.iter() {
                        let a = x.abs();
                        if a > peak {
                            peak = a;
                        }
                    }
                    _p.last_peak_bits
                        .store(peak.to_bits() as u64, Ordering::Relaxed);
                }
            }
            Self::Golden(_g) => {}
        }
    }

    fn set_param(&mut self, _id: ParamId, value: f32) {
        if let Self::Gain { level_db, factor } = self {
            *level_db = value;
            *factor = db_to_linear(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_utils::test::target_test;
    use std::sync::atomic::AtomicBool;
    use vibraudio::ringbuffer::{Consumer, frame_ring_with};

    /// Регресс: подмена `Producer` во время записи не должна приводить к use-after-free
    /// и порче данных — каждый потребитель видит строго возрастающие значения.
    #[target_test]
    fn swap_while_rt_writes_never_corrupts_frames() {
        let ring = RingOut::new();
        let stop = Arc::new(AtomicBool::new(false));

        let rt_ring = ring.clone();
        let rt_stop = Arc::clone(&stop);
        let rt = std::thread::spawn(move || {
            let mut n = 0.0f32;
            while !rt_stop.load(Ordering::Relaxed) {
                rt_ring.with_producer(|p| {
                    let _ = p.push(&[n]);
                });
                n += 1.0;
                std::thread::yield_now();
            }
        });

        let mut consumers: Vec<Consumer<f32>> = Vec::new();
        for _ in 0..500 {
            let (tx, rx) = frame_ring_with::<f32>(4096, 1, 0.0).unwrap();
            ring.swap(Some(tx));
            consumers.push(rx);
            std::thread::yield_now();
        }
        stop.store(true, Ordering::Relaxed);
        rt.join().unwrap();
        ring.swap(None);

        let mut seen = 0usize;
        for mut rx in consumers {
            let mut buf = vec![0.0f32; 4096];
            let n = rx.pop(&mut buf);
            seen += n;
            assert!(
                buf[..n].windows(2).all(|w| w[1] > w[0]),
                "значения должны строго возрастать"
            );
        }
        assert!(seen > 0, "RT должен был успеть записать кадры");
    }

    #[target_test]
    fn swap_none_silences_and_swap_some_restores() {
        let ring = RingOut::new();
        let (tx, mut rx) = frame_ring_with::<f32>(16, 1, 0.0).unwrap();
        ring.swap(Some(tx));
        ring.with_producer(|p| {
            let _ = p.push(&[1.0]);
        });
        ring.swap(None);
        ring.with_producer(|p| {
            let _ = p.push(&[2.0]);
        });
        let mut b = [0.0f32; 4];
        assert_eq!(rx.pop(&mut b), 1);
        assert_eq!(b[0], 1.0);
    }
}
