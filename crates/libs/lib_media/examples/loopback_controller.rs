//! Loopback через однородный граф `MediaController` и декларативную `GraphSchema`.
//!
//! Запуск:
//!   cargo run -p lib_media --example loopback_controller --offline

#[cfg(target_arch = "wasm32")]
fn main() {
    panic!("Native loopback example is not supported on wasm32");
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> lib_media::Result<()> {
    use lib_media::controller::{
        DeviceSelector, EffectSpec, GraphEdgeSpec, GraphNodeSpec, GraphSchema, MediaConfig,
        MediaController, NodeKindSpec,
    };
    use lib_media::engine::{NodeId, NodePort, ParamId};

    let mut media = MediaController::new(MediaConfig::voice_default())?;

    let mic = NodeId::new_v4();
    let hpf = NodeId::new_v4();
    let gain = NodeId::new_v4();
    let limiter = NodeId::new_v4();
    let spk = NodeId::new_v4();

    let mut schema = GraphSchema {
        nodes: vec![
            GraphNodeSpec {
                id: mic,
                spec: NodeKindSpec::Mic(DeviceSelector::Default),
            },
            GraphNodeSpec {
                id: hpf,
                spec: NodeKindSpec::Effect(EffectSpec::HighPass { cutoff_hz: 120.0 }),
            },
            GraphNodeSpec {
                id: gain,
                spec: NodeKindSpec::Effect(EffectSpec::Gain { level_db: 0.0 }),
            },
            GraphNodeSpec {
                id: limiter,
                spec: NodeKindSpec::Effect(EffectSpec::Limiter { threshold: 0.95 }),
            },
            GraphNodeSpec {
                id: spk,
                spec: NodeKindSpec::Speakers(DeviceSelector::Default),
            },
        ],
        edges: vec![
            GraphEdgeSpec::new(NodePort::new(mic), NodePort::new(hpf)),
            GraphEdgeSpec::new(NodePort::new(hpf), NodePort::new(gain)),
            GraphEdgeSpec::new(NodePort::new(gain), NodePort::new(limiter)),
            GraphEdgeSpec::new(NodePort::new(limiter), NodePort::new(spk)),
        ],
    };

    media.apply_schema(&schema)?;

    let snap = media.schema();
    println!(
        "Loopback запущен: {} узлов, {} рёбер.",
        snap.nodes.len(),
        snap.edges.len()
    );
    println!(
        "Команды: число (dB для Gain), 'b' (bypass HPF через apply_schema), 's' (reopen Speakers), Enter (выход)."
    );

    let mut line = String::new();
    let mut hpf_bypassed = false;
    loop {
        line.clear();
        if std::io::stdin().read_line(&mut line).is_err() {
            break;
        }
        let cmd = line.trim();
        if cmd.is_empty() {
            break;
        }

        if cmd == "b" {
            if !hpf_bypassed {
                schema.nodes.retain(|n| n.id != hpf);
                schema
                    .edges
                    .retain(|e| e.from.node() != hpf && e.to.node() != hpf);
                schema
                    .edges
                    .push(GraphEdgeSpec::new(NodePort::new(mic), NodePort::new(gain)));
                media.apply_schema(&schema)?;
                hpf_bypassed = true;
                println!("HPF вырезан через apply_schema.");
            } else {
                println!("HPF уже вырезан.");
            }
            continue;
        }

        if cmd == "s" {
            media.reconfigure_node(spk, NodeKindSpec::Speakers(DeviceSelector::Default))?;
            println!("Speakers переоткрыты без перестройки графа.");
            continue;
        }

        if let Ok(db) = cmd.parse::<f32>()
            && db.is_finite()
        {
            media.set_param(gain, ParamId(0), db)?;
            println!("Gain = {db:.1} dB");
        } else {
            println!("Неизвестная команда '{cmd}'. Введи число (dB), 'b', 's' или Enter.");
        }
    }

    if let Some(m) = media.metrics() {
        let tick = m.snapshot();
        println!(
            "Остановка: ticks={}, avg_tick_ns={}, max_tick_ns={}",
            tick.ticks,
            tick.avg_tick_ns(),
            tick.max_tick_ns
        );
    }
    media.stop();
    Ok(())
}
