use sqlx::PgPool;

use crate::ServiceConfig;

#[derive(Clone)]
pub struct AppState {
    pub config: ServiceConfig,

    pub db: PgPool,
}

impl AppState {
    pub fn new(config: ServiceConfig, db: PgPool) -> Self {
        Self { config, db }
    }

    pub fn config(&self) -> &ServiceConfig {
        &self.config
    }

    pub fn db(&self) -> &PgPool {
        &self.db
    }
}
