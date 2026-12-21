//! Loopback через однородный граф `MediaController`, `GlobalNet` и декларативную `GraphSchema`.
//!
//! Маршрут: Mic -> HPF -> Gain -> Limiter -> NetOut -> (in-memory transport) -> NetIn -> Speakers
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
    use lib_media::engine::nodes::spawn_global_net;
    use lib_media::engine::{NodeId, NodePort, ParamId};
    use lib_protocol::bytes::Bytes;
    use lib_protocol::{Identity, Slot, Ssrc};
    use lib_transport::datagram::{DatagramSender, DatagramStats};
    use lib_transport::{DatagramTransport, Result as TransportResult};
    use lib_utils::runtime::tokio;
    use std::sync::Arc;
    use tokio::sync::{Mutex, mpsc};

    /// Простой in-memory `DatagramTransport` для локального тестирования `NetOut -> NetIn`.
    #[derive(Clone)]
    struct LoopbackTransport {
        tx: mpsc::UnboundedSender<Bytes>,
        rx: Arc<Mutex<mpsc::UnboundedReceiver<Bytes>>>,
    }

    impl LoopbackTransport {
        fn new() -> Self {
            let (tx, rx) = mpsc::unbounded_channel();
            Self {
                tx,
                rx: Arc::new(Mutex::new(rx)),
            }
        }
    }

    impl DatagramTransport for LoopbackTransport {
        async fn send_datagram_inner(&self, data: Bytes) -> TransportResult<()> {
            let _ = self.tx.send(data);
            Ok(())
        }

        async fn receive_datagram_inner(&self) -> TransportResult<Bytes> {
            let mut rx = self.rx.lock().await;
            rx.recv()
                .await
                .ok_or_else(|| lib_transport::Error::ConnectionClosed)
        }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to build tokio runtime");
    let _enter = rt.enter();

    let mut media = MediaController::new(MediaConfig::voice_default())?;

    // 1. Создаём in-memory пару DatagramSender/DatagramReceiver и запускаем GlobalNet.
    let transport = LoopbackTransport::new();
    let stats = Arc::new(DatagramStats::default());
    let sender = DatagramSender::new(transport, stats);
    let receiver = sender.get_receiver();
    let net = spawn_global_net(sender, receiver);
    media.set_global_net(net);

    // 2. Один и тот же Identity, чтобы NetOut слал туда же, откуда читает NetIn.
    let loop_id = Identity(Ssrc(1), Slot(0));

    let mic = NodeId::new_v4();
    let hpf = NodeId::new_v4();
    let gain = NodeId::new_v4();
    let limiter = NodeId::new_v4();
    let net_out = NodeId::new_v4();
    let net_in = NodeId::new_v4();
    let spk = NodeId::new_v4();

    let mut schema = GraphSchema {
        nodes: vec![
            // Микрофон: источник реального времени. Захват с устройства по умолчанию,
            // тикает от device-callback и публикует кадры в свой выходной порт.
            GraphNodeSpec {
                id: mic,
                spec: NodeKindSpec::Mic(DeviceSelector::Default),
            },
            // HPF (high-pass filter, 120 Гц): срезает низкочастотный гул и грохот —
            // компьютерный шум, ветер, прикосновения к микрофону. Чистит сигнал до основной обработки.
            GraphNodeSpec {
                id: hpf,
                spec: NodeKindSpec::Effect(EffectSpec::HighPass { cutoff_hz: 120.0 }),
            },
            // Гейн: управляемое усиление/ослабление в дБ. Параметр меняется живьём
            // командой `set_param` (число в REPL) — без пересборки графа и коммитов.
            GraphNodeSpec {
                id: gain,
                spec: NodeKindSpec::Effect(EffectSpec::Gain { level_db: 0.0 }),
            },
            // Лимитер: жёсткий потолок по амплитуде (threshold 0.95). Гасит пики,
            // чтобы громкие звуки не перегружали кодек и не щёлкали на приёме.
            GraphNodeSpec {
                id: limiter,
                spec: NodeKindSpec::Effect(EffectSpec::Limiter { threshold: 0.95 }),
            },
            // NetOut: сетевой выход. Кодирует поток в Opus, пакует в дейтаграммы
            // и отправляет через транспорт по своему identity (SSRC + slot).
            GraphNodeSpec {
                id: net_out,
                spec: NodeKindSpec::NetOut { identity: loop_id },
            },
            // NetIn: сетевой вход. Принимает дейтаграммы с тем же identity,
            // декодирует Opus обратно в аудио. Через loopback-транспорт
            // пакеты NetOut возвращаются сюда — эмуляция сетевого пути.
            GraphNodeSpec {
                id: net_in,
                spec: NodeKindSpec::NetIn { identity: loop_id },
            },
            // Динамики: вывод декодированного звука на устройство по умолчанию.
            // Reopen (`s` в REPL) пересоздаёт устройство без перестройки графа.
            GraphNodeSpec {
                id: spk,
                spec: NodeKindSpec::Speakers(DeviceSelector::Default),
            },
        ],
        edges: vec![
            // TX: Mic -> HPF -> Gain -> Limiter -> NetOut
            GraphEdgeSpec::new(NodePort::new(mic), NodePort::new(hpf)),
            GraphEdgeSpec::new(NodePort::new(hpf), NodePort::new(gain)),
            GraphEdgeSpec::new(NodePort::new(gain), NodePort::new(limiter)),
            GraphEdgeSpec::new(NodePort::new(limiter), NodePort::new(net_out)),
            // RX: NetIn -> Speakers
            GraphEdgeSpec::new(NodePort::new(net_in), NodePort::new(spk)),
        ],
    };

    media.apply_schema(&schema)?;

    let snap = media.schema();
    println!(
        "Net Loopback запущен: {} узлов, {} рёбер.",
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
