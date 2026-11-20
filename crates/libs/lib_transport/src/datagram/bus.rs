use lib_bus::{Bus, BusHandler, BusKind, BusReceiverAsync, BusSender, Priority, PublisherSender};

use crate::datagram::ReceivedDatagram;

impl BusKind for ReceivedDatagram {
    const CHANNEL_CAPACITY: usize = 256;
    const COMMAND_CAPACITY: usize = 16;
    const THREAD_PRIORITY: Priority = Priority::Highest;
    type InnerCommand = ();
}

pub type VoiceBus = Bus<ReceivedDatagram>;
pub type VoiceBusHandler = BusHandler<ReceivedDatagram>;
pub type VoiceBusSender = BusSender<ReceivedDatagram>;
pub type VoicePublisher = PublisherSender<ReceivedDatagram>;
pub type VoiceStreamAsync = BusReceiverAsync<ReceivedDatagram>;
