//! Crate config

use grapple_utils::envs::{get, Result};
use std::sync::OnceLock;

pub fn web_config() -> &'static WebConfig {
    static INSTANCE: OnceLock<WebConfig> = OnceLock::new();

    INSTANCE.get_or_init(|| {
        WebConfig::load_from_env()
            .unwrap_or_else(|ex| panic!("FATAL - WHOLE LOADING CONF - Cause: {ex:?}"))
    })
}

#[allow(non_snake_case)]
#[derive(Debug)]
pub struct WebConfig {
    pub WEB_FOLDER: String,
}

impl WebConfig {
    fn load_from_env() -> Result<WebConfig> {
        Ok(WebConfig {
            WEB_FOLDER: get("WEB_FOLDER")?,
        })
    }
}
