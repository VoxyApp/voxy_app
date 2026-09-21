//! Crate config

use grapple_utils::envs::{get, get_parse, Result};
use lib_web::protocol::uuid::Uuid;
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
    pub CLIENT_SECRET_HASH_SCHEME: String,
    pub PWD_HASH_SCHEME: String,
    pub PWD_COMMON_FILENAME: String,
    pub SESSION_EXP_DURATION_SEC: u64,

    pub ACCESS_TOKEN_DURATION_SEC: u64,
    pub REFRESH_TOKEN_DURATION_SEC: u64,
    pub ID_TOKEN_DURATION_SEC: u64,

    pub ISSUER_UUID: Uuid,
}

impl ServiceConfig {
    fn load_from_env() -> Result<ServiceConfig> {
        Ok(ServiceConfig {
            CLIENT_SECRET_HASH_SCHEME: get("CLIENT_SECRET_HASH_SCHEME")?,
            PWD_HASH_SCHEME: get("PWD_HASH_SCHEME")?,
            PWD_COMMON_FILENAME: get("PWD_COMMON_FILENAME")?,
            SESSION_EXP_DURATION_SEC: get_parse("SESSION_EXP_DURATION_SEC")?,

            ACCESS_TOKEN_DURATION_SEC: get_parse("ACCESS_TOKEN_DURATION_SEC")?,
            REFRESH_TOKEN_DURATION_SEC: get_parse("REFRESH_TOKEN_DURATION_SEC")?,
            ID_TOKEN_DURATION_SEC: get_parse("ID_TOKEN_DURATION_SEC")?,

            ISSUER_UUID: get_parse("ISSUER_UUID")?,
        })
    }
}
