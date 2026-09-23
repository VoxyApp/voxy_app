//! Database layer: pool setup + repositories.
//!
//! Repositories (`UserRepository`, `ClientRepository`, ...) will be added
//! on stage 2. For now only the pool builder lives here.

// pub mod bench;
pub mod models;
// pub mod repos;
pub mod reset;

use crate::config::ServiceConfig;
use crate::{Error, Result};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

/// Build a PostgreSQL connection pool from config.
pub async fn build_pool(config: &ServiceConfig) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(config.DB_MAX_CONNECTIONS)
        .min_connections(config.DB_MIN_CONNECTIONS)
        .acquire_timeout(config.DB_ACQUIRE_TIMEOUT)
        .test_before_acquire(false)
        .connect(&config.POSTGRES_DATABASE_URL)
        .await?;

    sqlx::query("SELECT 1").execute(&pool).await?;

    tracing::info!(
        max = config.DB_MAX_CONNECTIONS,
        min = config.DB_MIN_CONNECTIONS,
        "✅ PostgreSQL pool ready"
    );

    Ok(pool)
}

/// Run pending migrations from `./migrations`.
pub async fn run_migrations(pool: &PgPool) -> Result<()> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .map_err(|e| Error::Internal(format!("migration failed: {e}")))?;

    tracing::info!("✅ Migrations applied");
    Ok(())
}

/// Small helper: ping the DB (used by `/health`).
pub async fn ping(pool: &PgPool) -> bool {
    sqlx::query("SELECT 1").execute(pool).await.is_ok()
}
