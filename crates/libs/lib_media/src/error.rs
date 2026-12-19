//! Errors for the bus layer.

use thiserror::Error;

use crate::engine;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Engine schema errors: {0}")]
    Engine(#[from] engine::SchemaErrors),
    #[error("Vibraudio error: {0}")]
    Vibraudio(#[from] vibraudio::core::Error),
    #[error("QUIC error: {0}")]
    Quic(#[from] lib_transport::Error),
    #[error("Bus error: {0}")]
    Bus(#[from] lib_bus::Error),
    #[error("Opus error: {0}")]
    Opus(&'static str),
    #[error("Mp3 error: {0}")]
    Mp3(String),
    #[error("Controller error: {0}")]
    Controller(String),
    #[error("Preset error: {0}")]
    Preset(String),
}

unsafe impl Send for Error {}
