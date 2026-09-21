//! Crate contains all web logic, shared across services

pub mod core;
pub mod log;
pub mod middleware;
pub mod oauth2;
pub mod routes;
pub mod state;
pub mod utils;
pub mod validate;

pub mod auth {
    pub use lib_auth::*;
}

pub mod protocol {
    pub use lib_protocol::*;
}

mod config;
mod error;

pub use config::web_config;
pub use error::{Error, Result};
