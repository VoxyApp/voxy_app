use crossfire::mpsc;

use crate::command::{ConnectionCommand, OrchestratorCommand};
use crate::event::StreamEvent;
use crate::role::ServiceRole;

pub type OrchCmdTx<S> = crossfire::MAsyncTx<mpsc::Array<OrchestratorCommand<S>>>;
pub type OrchCmdRx<S> = crossfire::AsyncRx<mpsc::Array<OrchestratorCommand<S>>>;

pub type ConnCmdTx<S> = crossfire::MAsyncTx<mpsc::Array<ConnectionCommand<S>>>;
pub type ConnCmdRx<S> = crossfire::AsyncRx<mpsc::Array<ConnectionCommand<S>>>;

pub type StreamEventTx<S> = crossfire::MAsyncTx<mpsc::Array<StreamEvent<S>>>;
pub type StreamEventRx<S> = crossfire::AsyncRx<mpsc::Array<StreamEvent<S>>>;

/// Orchestrator channel — one per service instance, sized by the caller
/// (`Runtime::spawn`). Service-wide burst tolerance.
pub fn orchestrator_channel<S: ServiceRole>(size: usize) -> (OrchCmdTx<S>, OrchCmdRx<S>) {
    crossfire::mpsc::bounded_async(size)
}

/// Per-connection command channel. Size comes from
/// [`ServiceRole::CONN_CHANNEL_SIZE`].
pub fn conn_channel<S: ServiceRole>() -> (ConnCmdTx<S>, ConnCmdRx<S>) {
    crossfire::mpsc::bounded_async(S::CONN_CHANNEL_SIZE)
}

/// Per-stream event channel. Size comes from
/// [`ServiceRole::STREAM_CHANNEL_SIZE`].
pub fn stream_channel<S: ServiceRole>() -> (StreamEventTx<S>, StreamEventRx<S>) {
    crossfire::mpsc::bounded_async(S::STREAM_CHANNEL_SIZE)
}
