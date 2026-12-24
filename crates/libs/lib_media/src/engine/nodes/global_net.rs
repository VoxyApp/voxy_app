//! `GlobalNet` — async-слой сетевого ввода-вывода вне RT-потока.
//!
//! Читает `ReceivedDatagram` из `DatagramReceiver<T>` и без блокировок кладёт `NetPacket`
//! напрямую в `spsc::Tx<NetPacket>` нужной `NetInNode` по `Identity`.
//! Для отправки выгребает `EncodedPacket` из `spsc::Rx<EncodedPacket>` и шлёт через
//! `DatagramSender::send_opus`.

use lib_protocol::Identity;
use lib_transport::DatagramTransport;
use lib_transport::datagram::{DatagramReceiver, DatagramSender, DatagramType};
use lib_utils::runtime::tokio;
use lib_utils::time::Instant;
use rustc_hash::FxHashMap;
use std::time::Duration;
use tracing::warn;

use crate::audio::{OPUS_FRAME_DURATION_MS, OPUS_SAMPLE_RATE};
use crate::engine::spsc;

use super::net::{EncodedPacket, NetPacket};

/// Команды управления маршрутами `GlobalNet`.
pub enum GlobalNetCmd {
    /// Зарегистрировать приёмник для входящего `Identity`.
    RegisterIn {
        identity: Identity,
        tx: spsc::Tx<NetPacket>,
    },
    /// Удалить приёмник для `Identity`.
    UnregisterIn(Identity),
    /// Добавить исходящую очередь от `NetOutNode` (и при необходимости зарегистрировать слот).
    RegisterOut {
        identity: Identity,
        rx: spsc::Rx<EncodedPacket>,
    },
    /// Удалить исходящую очередь по `Identity`.
    UnregisterOut(Identity),
    /// Остановить воркер.
    Stop,
}

/// Ручка управления работающим `GlobalNet`.
pub struct GlobalNetHandle {
    cmd_tx: tokio::sync::mpsc::UnboundedSender<GlobalNetCmd>,
    #[allow(dead_code)]
    task: tokio::task::JoinHandle<()>,
}

impl GlobalNetHandle {
    pub fn register_in(&self, identity: Identity, tx: spsc::Tx<NetPacket>) {
        let _ = self.cmd_tx.send(GlobalNetCmd::RegisterIn { identity, tx });
    }

    pub fn unregister_in(&self, identity: Identity) {
        let _ = self.cmd_tx.send(GlobalNetCmd::UnregisterIn(identity));
    }

    pub fn register_out(&self, identity: Identity, rx: spsc::Rx<EncodedPacket>) {
        let _ = self.cmd_tx.send(GlobalNetCmd::RegisterOut { identity, rx });
    }

    pub fn unregister_out(&self, identity: Identity) {
        let _ = self.cmd_tx.send(GlobalNetCmd::UnregisterOut(identity));
    }

    pub fn stop(&self) {
        let _ = self.cmd_tx.send(GlobalNetCmd::Stop);
    }
}

/// Запускает `GlobalNet` в tokio-рантайме поверх пары `DatagramSender` + `DatagramReceiver`.
pub fn spawn_global_net<T: DatagramTransport + Clone + 'static>(
    mut sender: DatagramSender<T>,
    receiver: DatagramReceiver<T>,
) -> GlobalNetHandle {
    let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();

    let task = tokio::spawn(async move {
        let start = Instant::now();
        let mut in_routes: FxHashMap<Identity, spsc::Tx<NetPacket>> = FxHashMap::default();
        let mut out_routes: FxHashMap<Identity, spsc::Rx<EncodedPacket>> = FxHashMap::default();

        // Периодический опрос исходящих SPSC (5 мс для 20 мс кадров без busy-loop).
        let mut flush = tokio::time::interval(Duration::from_millis(5));
        #[cfg(not(target_arch = "wasm32"))]
        flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                Some(cmd) = cmd_rx.recv() => {
                    match cmd {
                        GlobalNetCmd::RegisterIn { identity, tx } => {
                            in_routes.insert(identity, tx);
                        }
                        GlobalNetCmd::UnregisterIn(identity) => {
                            in_routes.remove(&identity);
                        }
                        GlobalNetCmd::RegisterOut { identity, rx } => {
                            // Поток регистрируется по полной `Identity` (ssrc + slot): состояние
                            // seq/timestamp у разных плагинов с одинаковым слотом независимо.
                            sender.add_stream(
                                identity,
                                OPUS_SAMPLE_RATE as u32,
                                OPUS_FRAME_DURATION_MS as u32,
                            );
                            out_routes.insert(identity, rx);
                        }
                        GlobalNetCmd::UnregisterOut(identity) => {
                            out_routes.remove(&identity);
                            sender.remove_stream(identity);
                        }
                        GlobalNetCmd::Stop => break,
                    }
                }
                maybe_dtg = receiver.receive() => {
                    let Some(dtg) = maybe_dtg else {
                        continue;
                    };
                    if dtg.typ != DatagramType::Voice {
                        continue;
                    }
                    if let Some(tx) = in_routes.get_mut(&dtg.identity) {
                        let arrival_us = start.elapsed().as_micros() as u64;
                        let _ = tx.try_push(NetPacket {
                            seq: dtg.sequence,
                            timestamp: dtg.timestamp,
                            arrival_us,
                            flags: dtg.flags,
                            payload: dtg.data, // zero-copy move Bytes
                        });
                    }
                }
                _ = flush.tick() => {
                    for rx in out_routes.values_mut() {
                        while let Some(pkt) = rx.try_pop() {
                            if let Err(e) = sender
                                .send_opus_at(pkt.as_slice(), pkt.identity, pkt.media_position)
                                .await {
                                warn!("GlobalNet: failed to send packet: {e}");
                            }
                        }
                    }
                }
            }
        }
    });

    GlobalNetHandle { cmd_tx, task }
}
