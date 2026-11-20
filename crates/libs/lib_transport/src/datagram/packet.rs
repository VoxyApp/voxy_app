use crate::datagram::{DatagramFlags, DatagramType};
use bytes::Bytes;
use lib_protocol::{Identity, Slot, Ssrc};

#[derive(Debug, Clone)]
pub struct ReceivedDatagram {
    pub typ: DatagramType,
    pub identity: Identity,
    pub sequence: u32,
    pub flags: DatagramFlags,
    pub timestamp: u32,
    pub data: Bytes,
    pub raw: Bytes,
}

impl ReceivedDatagram {
    pub const fn ssrc(&self) -> Ssrc {
        self.identity.ssrc()
    }

    pub const fn slot(&self) -> Slot {
        self.identity.slot()
    }
}
