use lib_protocol::identifiers::StreamId;
use lib_services::gateway::GatewayCommand;
use lib_services::stream::StreamType;

/// Sent from Connection to a specific stream handler.
pub enum StreamEvent {
    Outbound(OutboundMessage),
    Close,
    /// A child stream closed. Sent to the master's event channel.
    ChildClosed {
        stream_id: StreamId,
        ty: StreamType,
    },
}

/// Wire payloads to client. Empty until outbound messages are added.
pub enum OutboundMessage {}

/// Inbound payloads from client, dispatched to Service.
pub enum InboundMessage {
    Control(GatewayCommand),
    VoiceControl { key: StreamId, msg: GatewayCommand },
}
