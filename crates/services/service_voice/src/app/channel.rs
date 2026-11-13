use crossfire::mpsc;

pub enum ServiceCommand {}

pub type ServiceCmdTx = crossfire::MTx<mpsc::Array<ServiceCommand>>;
pub type ServiceCmdTxAsync = crossfire::MAsyncTx<mpsc::Array<ServiceCommand>>;
pub type ServiceCmdRx = crossfire::Rx<mpsc::Array<ServiceCommand>>;
pub type ServiceCmdRxAsync = crossfire::AsyncRx<mpsc::Array<ServiceCommand>>;
