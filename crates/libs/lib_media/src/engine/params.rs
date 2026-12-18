//! Неблокирующая SPSC-очередь команд параметров для RT-раннера.
//!
//! Позволяет передавать обновления параметров (`NodeId`, `ParamId`, `f32`)
//! с потока управления/UI на RT-поток без мьютексов и аллокаций на горячем пути.

use rustc_hash::FxHashMap;

use super::bus::NodeId;
use super::kind::AudioPcmKind;
use super::node::{Node, ParamId};
use super::spsc::{self, Rx, Tx};

/// Команда изменения параметра конкретного узла в RT-графе.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamCmd {
    pub node_id: NodeId,
    pub param_id: ParamId,
    pub value: f32,
}

impl ParamCmd {
    #[inline]
    pub const fn new(node_id: NodeId, param_id: ParamId, value: f32) -> Self {
        Self {
            node_id,
            param_id,
            value,
        }
    }
}

pub struct ParamSender {
    tx: Tx<ParamCmd>,
}

impl ParamSender {
    /// Пытается положить команду без блокировок и аллокаций.
    #[inline]
    pub fn try_send(&mut self, cmd: ParamCmd) -> Result<(), ParamCmd> {
        self.tx.try_push(cmd)
    }

    /// Удобный хелпер для отправки пары `(param_id, value)` узлу `node_id`.
    #[inline]
    pub fn try_set(
        &mut self,
        node_id: NodeId,
        param_id: ParamId,
        value: f32,
    ) -> Result<(), ParamCmd> {
        self.tx.try_push(ParamCmd::new(node_id, param_id, value))
    }
}

/// Приёмник команд параметров (используется на RT-потоке в `AudioRunner`).
pub struct ParamReceiver {
    rx: Rx<ParamCmd>,
}

impl ParamReceiver {
    /// Применяет все накопившиеся команды к узлам без аллокаций.
    #[inline]
    pub fn drain_into<N: Node<AudioPcmKind>>(&mut self, nodes: &mut FxHashMap<NodeId, N>) -> usize {
        let mut applied = 0usize;
        while let Some(cmd) = self.rx.try_pop() {
            if let Some(node) = nodes.get_mut(&cmd.node_id) {
                node.set_param(cmd.param_id, cmd.value);
                applied += 1;
            }
        }
        applied
    }
}

/// Создаёт пару `(ParamSender, ParamReceiver)` с предвыделенным буфером.
pub fn param_channel(capacity: usize) -> (ParamSender, ParamReceiver) {
    let (tx, rx) = spsc::channel(capacity);
    (ParamSender { tx }, ParamReceiver { rx })
}
