//! Crate config

use grapple_utils::envs::{Result, get};
use std::sync::OnceLock;

pub fn service_config() -> &'static ServiceConfig {
    static INSTANCE: OnceLock<ServiceConfig> = OnceLock::new();

    INSTANCE.get_or_init(|| {
        ServiceConfig::load_from_env()
            .unwrap_or_else(|ex| panic!("FATAL - WHOLE LOADING CONF - Cause: {ex:?}"))
    })
}

#[allow(non_snake_case)]
#[derive(Debug)]
pub struct ServiceConfig {
    pub CLIENT_UUID: String,
    pub KEYS_FOLDER: String,
}

impl ServiceConfig {
    fn load_from_env() -> Result<ServiceConfig> {
        Ok(ServiceConfig {
            CLIENT_UUID: get("CLIENT_UUID")?,
            KEYS_FOLDER: get("KEYS_FOLDER")?,
        })
    }
}
