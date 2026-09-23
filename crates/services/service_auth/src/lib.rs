pub mod consts;
pub mod db;
pub mod domain;
// pub mod services;
pub mod state;
pub mod utils;
pub mod web;

mod config;
mod error;

pub use config::{ServiceConfig, service_config};
pub use error::{Error, Result};
