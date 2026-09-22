pub mod _dev;
pub mod consts;
pub mod crypt;
pub mod services;
pub mod state;
pub mod web;

mod config;
mod error;
mod models;
mod lib_web;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
pub use config::service_config;
pub use error::{Error, Result};
use lib_web::core::db::scylla::stream::PagableCharybdisStream;
use lib_web::core::db::Pagable;
use lib_web::core::mm::ModelManager;
use lib_web::oauth2::tenants::TenantCache;
use lib_web::protocol::identifiers::{ClientId, TenantId};
use serde_json::json;

use crate::models::auth::client_info::ClientInfoValidate;
use crate::models::auth::tenant::Tenant;
use crate::state::AuthState;
use lib_web::middleware::mw_auth::AllowedClients;
use std::collections::{HashMap, HashSet};
use tokio::fs::File;
use tokio::io::{AsyncBufReadExt, BufReader};
use tracing::info;

pub async fn health_check(State(state): State<AuthState>) -> impl IntoResponse {
    // Проверяем ScyllaDB
    let scylla_ok = state
        .mm
        .scylla_unwrap()
        .execute("SELECT now() FROM system.local", ())
        .await
        .is_ok();

    // Проверяем Redis
    let redis_ok = state.mm.redis_unwrap().ping().await.is_ok();

    let status = if scylla_ok && redis_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    (
        status,
        Json(json!({
            "status": if scylla_ok && redis_ok { "healthy" } else { "unhealthy" },
            "services": {
                "scylla": scylla_ok,
                "redis": redis_ok
            },
            "timestamp": chrono::Utc::now().to_rfc3339()
        })),
    )
}

pub async fn init_clients(mm: &ModelManager) -> Result<()> {
    info!("Initializing clients");

    let scylla = mm.scylla_unwrap();
    let redis = mm.redis_unwrap();

    // get client from db
    let clients = scylla
        .stream(ClientInfoValidate::find_by_is_active(true))
        .await?
        .try_collect()
        .await?;

    // Collect ids
    let client_ids: HashSet<ClientId> = clients.iter().map(|client| client.id).collect();

    info!("Allowed clients: {:?}", client_ids);

    // Cache clients
    let allowed_clients = AllowedClients::new(client_ids);
    redis.set(&allowed_clients).await?;

    Ok(())
}

pub async fn init_tenants(mm: &ModelManager) -> Result<TenantCache> {
    let scylla = mm.scylla_unwrap();

    info!("Loading tenants into cache...");

    let tenants_stream = scylla.stream(Tenant::find_by_is_deleted(false)).await?;
    let mut tenants_pagable = PagableCharybdisStream::new(tenants_stream, 100);

    let mut by_subdomain = HashMap::new();
    let mut by_id = HashMap::new();

    // Добавляем платформу
    by_subdomain.insert("".to_string(), TenantId::SERVICE);
    by_subdomain.insert("0".to_string(), TenantId::SERVICE);
    by_id.insert(TenantId::SERVICE, "".to_string());

    let mut count = 0;

    // Добавляем организации
    while let Some(page) = tenants_pagable.next_page().await {
        for tenant in page {
            by_subdomain.insert(tenant.subdomain.clone(), tenant.id);
            by_id.insert(tenant.id, tenant.subdomain.clone());
            count += 1;
        }
    }

    info!("Loaded {} tenants into cache", count);

    Ok(TenantCache::from(by_subdomain, by_id))
}

pub async fn init_common_passwords() -> Result<()> {
    let filename = &service_config().PWD_COMMON_FILENAME;

    info!("Loading common passwords from: {}", filename);

    // Открываем файл
    let file = File::open(filename)
        .await
        .map_err(|_| Error::CommonPasswordsFileNotExists)?;

    let reader = BufReader::new(file);
    let mut lines = reader.lines();

    let mut passwords = HashSet::new();
    let mut line_count = 0;
    let mut empty_lines = 0;

    // Читаем построчно
    while let Some(line) = lines.next_line().await? {
        line_count += 1;

        let trimmed = line.trim();

        if trimmed.is_empty() || trimmed.starts_with('#') {
            empty_lines += 1;
            continue;
        }

        passwords.insert(trimmed.to_lowercase());
    }

    if passwords.is_empty() {
        return Err(Error::CommonPasswordsFileEmpty);
    }

    info!(
        "Loaded {} common passwords from {} (total lines: {}, filtered: {})",
        passwords.len(),
        filename,
        line_count,
        empty_lines
    );

    // Инициализируем
    lib_web::oauth2::passwords::init_common_passwords(passwords);

    Ok(())
}
