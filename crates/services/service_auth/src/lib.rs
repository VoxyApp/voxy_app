pub mod consts;
pub mod ctx;
pub mod db;
pub mod demo;
pub mod oauth2;
pub mod services;
pub mod state;
pub mod web;

mod config;
mod error;

#[cfg(test)]
mod test_utils;

pub use config::{ServiceConfig, service_config};
pub use error::{Error, Result};
