use lib_protocol::identifiers::StreamId;
use lib_transport::stream::Kind;

use crate::role::ServiceRole;

pub enum StreamEvent<S: ServiceRole> {
    Outbound(OutboundMessage<S>),
    Close,
    ChildClosed { stream_id: StreamId, kind: Kind },
}

pub enum OutboundMessage<S: ServiceRole> {
    Control(S::ControlOut),
    Stream(S::StreamEvent),
}

pub enum InboundMessage<S: ServiceRole> {
    Control(S::ControlIn),
    Stream {
        stream_id: StreamId,
        cmd: S::StreamCommand,
    },
}
