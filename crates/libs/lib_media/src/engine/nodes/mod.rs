pub mod global_net;
pub mod net;

pub use global_net::{GlobalNetCmd, GlobalNetHandle, spawn_global_net};
pub use net::{EncodedPacket, NetInNode, NetOutNode, NetPacket, net_in_channel, net_out_channel};
