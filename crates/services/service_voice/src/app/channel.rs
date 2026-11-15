use crossfire::mpsc;

use crate::app::command::{ConnectionCommand, ServiceCommand};
use crate::app::event::StreamEvent;

pub type ServiceCmdTx = crossfire::MTx<mpsc::Array<ServiceCommand>>;
pub type ServiceCmdTxAsync = crossfire::MAsyncTx<mpsc::Array<ServiceCommand>>;
pub type ServiceCmdRx = crossfire::Rx<mpsc::Array<ServiceCommand>>;
pub type ServiceCmdRxAsync = crossfire::AsyncRx<mpsc::Array<ServiceCommand>>;

pub type ConnCmdTxAsync = crossfire::MAsyncTx<mpsc::Array<ConnectionCommand>>;
pub type ConnCmdRxAsync = crossfire::AsyncRx<mpsc::Array<ConnectionCommand>>;

pub type StreamEventTx = crossfire::MAsyncTx<mpsc::Array<StreamEvent>>;
pub type StreamEventRx = crossfire::AsyncRx<mpsc::Array<StreamEvent>>;

pub fn conn_channel(size: usize) -> (ConnCmdTxAsync, ConnCmdRxAsync) {
    crossfire::mpsc::bounded_async(size)
}

pub fn stream_channel(size: usize) -> (StreamEventTx, StreamEventRx) {
    crossfire::mpsc::bounded_async(size)
}

pub fn service_channel(size: usize) -> (ServiceCmdTxAsync, ServiceCmdRxAsync) {
    crossfire::mpsc::bounded_async(size)
}
