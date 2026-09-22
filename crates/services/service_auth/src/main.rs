use grapple_utils::envs;
use lib_protocol::Flags;
use lib_protocol::identifiers::{IdUuid, TenantId, UserId};
use lib_protocol::random::{RandomParams, string::RandomStringParams};
use service_auth::db::repos::user_repo::UserRepo;
use service_auth::state::AppState;
use service_auth::{Error, Result, db, domain, web};
use service_auth::{ServiceConfig, service_config};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::signal;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    let config = ServiceConfig::load_from_env()?;
    tracing::info!("configuration loaded: {config:#?}");

    let pool = db::build_pool(&config).await?;
    db::run_migrations(&pool).await?;

    if std::env::var("RUN_DB_BENCH").is_ok() {
        db::bench::run(&pool).await?;
        return Ok(());
    }

    let state = AppState::new(config.clone(), pool);
    let app = web::build_router(state);

    let listener = TcpListener::bind(&config.BIND_ADDRESS).await?;
    tracing::info!("🚀 listening on {}", listener.local_addr()?);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("👋 shutdown complete");

    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("service_auth=debug,lib_token=debug,lib_protocol=debug,sqlx=warn")
    });

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_target(true))
        .init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("received Ctrl+C"),
        _ = terminate => tracing::info!("received SIGTERM"),
    }

    tokio::time::sleep(Duration::from_millis(50)).await;
}
