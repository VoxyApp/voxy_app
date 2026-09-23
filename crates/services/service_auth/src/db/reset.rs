//! Dev-only database reset.
//!
//! Controlled by `RESET_DB=1` env. Drops and recreates the `public` schema,
//! then `main` re-applies migrations.
//!
//! **DANGER**: this deletes everything.

use lib_sqlx::sqlx;
use sqlx::PgPool;

use crate::error::Result;

/// Drop and recreate the `public` schema if `RESET_DB` is set.
pub async fn reset_if_requested(pool: &PgPool) -> Result<()> {
    if std::env::var("RESET_DB").is_err() {
        return Ok(());
    }

    tracing::warn!("⚠️  RESET_DB is set — dropping public schema");

    sqlx::query("DROP SCHEMA IF EXISTS public CASCADE")
        .execute(pool)
        .await?;
    sqlx::query("CREATE SCHEMA public").execute(pool).await?;

    tracing::warn!("✅ schema dropped");

    Ok(())
}
