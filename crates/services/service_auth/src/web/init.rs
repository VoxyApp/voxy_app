//! Startup initializers: KeyStore, tenant cache, allowed-clients cache.

use std::collections::HashSet;
use std::sync::Arc;

use grapple_db::redis::Client as RedisClient;
use lib_protocol::{
    identifiers::{ClientId, TenantId},
    uuid,
};
use lib_sqlx::FromDb;
use lib_sqlx::sqlx::PgPool;
use lib_token::keystore::{KeyFile, KeyStore, KeyStoreConfig};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::consts::key_id;
use crate::db::models::tenant::DbTenantInit;
use crate::error::{Error, Result};
use crate::web::{AllowedClients, TenantCache};

pub fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("service_auth=debug,lib_token=debug,lib_protocol=debug,sqlx=warn")
    });

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_target(true))
        .init();
}

// =============================================================
// KeyStore
// =============================================================

pub async fn init_keystore(keys_dir: &'static str) -> Result<KeyStore> {
    let ks_config = KeyStoreConfig {
        keys_dir: keys_dir.into(),
        keys: vec![
            (
                key_id::ACCESS,
                KeyFile::new()
                    .with_private_raw("access_token.key")
                    .with_public_raw("access_token.pub"),
            ),
            (
                key_id::REFRESH,
                KeyFile::new()
                    .with_private_raw("refresh_token.key")
                    .with_public_raw("refresh_token.pub"),
            ),
            (
                key_id::ID,
                KeyFile::new()
                    .with_private_raw("id_token.key")
                    .with_public_raw("id_token.pub"),
            ),
            (
                key_id::TMP,
                KeyFile::new()
                    .with_private_raw("tmp_token.key")
                    .with_public_raw("tmp_token.pub"),
            ),
            (
                key_id::CSRF,
                KeyFile::new()
                    .with_private_raw("csrf_token.key")
                    .with_public_raw("csrf_token.pub"),
            ),
        ],
    };

    KeyStore::from_config(ks_config).await.map_err(Error::from)
}

// =============================================================
// TenantCache
// =============================================================

pub async fn init_tenants(pool: &PgPool) -> Result<TenantCache> {
    tracing::info!("loading tenants into cache...");

    let tenants = DbTenantInit::find_all(pool).await?;
    //todo добавить фильтр на where is_deleted = false

    let tenant_cache = TenantCache::new();
    tenant_cache.insert(String::new(), TenantId::SERVICE);

    let mut count = 1usize;
    for t in tenants {
        if t.is_deleted || t.id == TenantId::SERVICE {
            continue;
        }
        tenant_cache.insert(t.subdomain, t.id);
        count += 1;
    }

    tracing::info!(count, "✅ tenants loaded");

    Ok(tenant_cache)
}

// =============================================================
// AllowedClients
// =============================================================

pub async fn init_clients(pool: &PgPool, redis: &RedisClient) -> Result<Arc<AllowedClients>> {
    tracing::info!("loading allowed clients...");

    let rows: Vec<(i64, uuid::Uuid)> =
        sqlx::query_as("SELECT tenant_id, id FROM clients WHERE is_active = true")
            .fetch_all(pool)
            .await?;

    let client_ids: HashSet<(TenantId, ClientId)> = rows
        .into_iter()
        .map(|(tenant_id, id)| (TenantId::from_db(tenant_id), ClientId::from_db(id)))
        .collect();

    tracing::info!(?client_ids, "Allowed clients");

    let allowed_clients = Arc::new(AllowedClients::new(client_ids));

    redis.set(allowed_clients.as_ref()).await?;

    Ok(allowed_clients)
}
