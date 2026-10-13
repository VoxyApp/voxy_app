//! Общие алиасы каналов для шины.

pub type BusSender<T> = crossfire::Tx<crossfire::spsc::Array<T>>;
pub type BusReceiver<T> = crossfire::Rx<crossfire::spsc::Array<T>>;
