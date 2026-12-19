//! Loopback-стенд поверх `MediaController` (старый `examples/loopback.rs` не трогаем).
//!
//! Пример запуска в CI без звуковой карты:
//! ```text
//! cargo run -p lib_media --example loopback_controller --offline -- \
//!     --profile voice --channels mono \
//!     --effect hpf --effect gate \
//!     --cost --test sanity --sim --duration 2
//! ```

use std::time::Duration;

use lib_media::controller::{
    ControllerNode, EffectSpec, MediaConfig, MediaController, RxOptions, SanityNode,
};
use lib_media::engine::{
    AudioRunner, FramePool, NodeId, RouteTable, SimClock, SlotProfile, TopicId,
};
use lib_protocol::{Identity, Slot, Ssrc};
use lib_utils::time::Instant;
use rustc_hash::FxHashMap;
use vibraudio::core::Channels;

struct Args {
    profile: SlotProfile,
    channels: Channels,
    effects: Vec<EffectSpec>,
    stats_interval_secs: u64,
    duration_secs: u64,
    with_cost: bool,
    test_sanity: bool,
    sim: bool,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            profile: SlotProfile::Voice,
            channels: Channels::Mono,
            effects: Vec::new(),
            stats_interval_secs: 2,
            duration_secs: 2,
            with_cost: false,
            test_sanity: false,
            sim: false,
        }
    }
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);

    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--profile" => match it.next().as_deref() {
                Some("music") => args.profile = SlotProfile::Music,
                _ => args.profile = SlotProfile::Voice,
            },
            "--channels" => match it.next().as_deref() {
                Some("stereo") => args.channels = Channels::Stereo,
                _ => args.channels = Channels::Mono,
            },
            "--effect" => {
                if let Some(name) = it.next() {
                    let spec = match name.as_str() {
                        "hpf" => EffectSpec::HighPass { cutoff_hz: 120.0 },
                        "gate" => EffectSpec::NoiseGate {
                            threshold: 0.01,
                            attack: 0.005,
                            release: 0.05,
                        },
                        "limiter" => EffectSpec::Limiter { threshold: 0.9 },
                        "gain" => EffectSpec::Gain { level_db: -3.0 },
                        other => {
                            eprintln!("unknown effect '{other}', skipping");
                            continue;
                        }
                    };
                    args.effects.push(spec);
                }
            }
            "--stats-interval" => {
                if let Some(v) = it.next() {
                    args.stats_interval_secs = v.trim_end_matches('s').parse().unwrap_or(2);
                }
            }
            "--duration" => {
                if let Some(v) = it.next() {
                    args.duration_secs = v.trim_end_matches('s').parse().unwrap_or(2);
                }
            }
            "--cost" => args.with_cost = true,
            "--test" => {
                if matches!(it.next().as_deref(), Some("sanity")) {
                    args.test_sanity = true;
                }
            }
            "--sim" => args.sim = true,
            "--input" | "--output" => {
                let _ = it.next();
            }
            _ => {}
        }
    }

    args
}

fn main() -> lib_media::Result<()> {
    let args = parse_args();
    let sample_rate = 48_000;
    let ch_count = match args.channels {
        Channels::Mono => 1,
        Channels::Stereo => 2,
    };
    let frame_samples = 960 * ch_count;

    let cfg = MediaConfig {
        sample_rate,
        frame_samples,
        channels: args.channels,
        pool_slots: 16,
        queue_capacity: 64,
        max_nodes: 64,
        with_metrics: args.with_cost,
    };

    let mut controller = MediaController::build(cfg)?;
    let handle = controller.subscribe(
        Identity(Ssrc(1), Slot(1)),
        RxOptions {
            profile: args.profile,
        },
    )?;

    // Находим созданный узел-источник по топику из снимка схемы.
    let mut prev_node = controller
        .schema()
        .nodes
        .iter()
        .find(|n| n.output_topic == Some(handle.topic))
        .map(|n| n.id)
        .expect("subscribed node must exist in schema");

    for effect in &args.effects {
        prev_node = controller.add_effect(prev_node, effect.clone())?;
    }

    if !args.sim {
        eprintln!("note: non-sim device I/O not wired yet; running SimClock loop");
    }

    let mut runner = AudioRunner::new(
        FramePool::new(16, frame_samples),
        sample_rate,
        args.channels,
        frame_samples,
        16,
        4,
    );
    if let Some(metrics) = controller.metrics() {
        runner = runner.with_metrics(metrics);
    }

    // Автономная проверка цепочки через SimClock + SanityNode.
    let mut clock = SimClock::new(sample_rate, frame_samples);
    let mut route = RouteTable::new();
    let src_id = NodeId::new_v4();
    let t_src = TopicId::new_v4();
    let sanity_id = NodeId::new_v4();
    let violations = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));

    let mut nodes: FxHashMap<NodeId, ControllerNode> = FxHashMap::default();
    if args.test_sanity {
        let sanity = ControllerNode::Sanity(SanityNode::new(violations.clone(), 2.0));
        route.register_node_with_ports(
            src_id,
            Some(t_src),
            Some(lib_media::engine::PortSpec::PCM_PLAIN),
            &[],
        );
        route.register_node_with_ports(
            sanity_id,
            None,
            None,
            &[lib_media::engine::PortSpec::PCM_PLAIN],
        );
        route.add_subscription(lib_media::engine::Subscription::audio(sanity_id, t_src));
        nodes.insert(sanity_id, sanity);
    } else {
        route.register_node_with_ports(
            src_id,
            Some(t_src),
            Some(lib_media::engine::PortSpec::PCM_PLAIN),
            &[],
        );
    }
    route.validate()?;

    let mut input_pool = FramePool::new(4, frame_samples);
    let started = Instant::now();
    let duration = Duration::from_secs(args.duration_secs);
    let stats_interval = Duration::from_secs(args.stats_interval_secs.max(1));
    let mut last_print = started;

    while started.elapsed() < duration {
        let (_ts, _seq) = clock.advance();
        if let Some(frame) = input_pool.produce_frame(
            frame_samples,
            sample_rate,
            args.channels,
            Identity(Ssrc(1), Slot(1)),
            |buf| buf.fill(0.1),
        ) {
            runner.tick(&route, &mut nodes, &[(t_src, frame)]);
        }

        if args.with_cost && last_print.elapsed() >= stats_interval {
            if let Some(m) = controller.metrics() {
                let s = m.snapshot();
                println!(
                    "ticks={} avg_tick_ns={} max_tick_ns={} pool_exhausted={}",
                    s.ticks,
                    s.avg_tick_ns(),
                    s.max_tick_ns,
                    s.pool_exhausted
                );
            }
            last_print = Instant::now();
        }
    }

    let v = violations.load(std::sync::atomic::Ordering::Relaxed);
    println!(
        "loopback_controller done: effects={} sanity_violations={}",
        args.effects.len(),
        v
    );
    Ok(())
}
