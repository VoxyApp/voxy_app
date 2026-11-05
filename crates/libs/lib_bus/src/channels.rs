//! Общие алиасы каналов для шины.

pub type BusSender<T> = crossfire::Tx<crossfire::spsc::Array<T>>;
pub type BusReceiver<T> = crossfire::Rx<crossfire::spsc::Array<T>>;

#[allow(unused)]
pub type BusSenderAsync<T> = crossfire::AsyncTx<crossfire::spsc::Array<T>>;
pub type BusReceiverAsync<T> = crossfire::AsyncRx<crossfire::spsc::Array<T>>;
