//! Startup initializers: KeyStore, tenant cache, allowed-clients cache.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dashmap::DashMap;
use grapple_db::redis::Client as RedisClient;
use lib_protocol::{
    identifiers::{ClientId, IdUuid, TenantId},
    uuid,
};
use lib_sqlx::sqlx::PgPool;
use lib_token::keystore::{KeyFile, KeyStore, KeyStoreConfig};

use crate::consts::key_id;
use crate::db::models::tenant::DbTenant;
use crate::error::{Error, Result};
use crate::web::{AllowedClients, TenantCache};

// =============================================================
// KeyStore
// =============================================================

pub async fn init_keystore() -> Result<KeyStore> {
    let ks_config = KeyStoreConfig {
        keys: vec![
            (
                key_id::ACCESS,
                KeyFile::new()
                    .with_private_raw("keys/access_token.key")
                    .with_public_raw("keys/access_token.pub"),
            ),
            (
                key_id::REFRESH,
                KeyFile::new()
                    .with_private_raw("keys/refresh_token.key")
                    .with_public_raw("keys/refresh_token.pub"),
            ),
            (
                key_id::ID,
                KeyFile::new()
                    .with_private_raw("keys/id_token.key")
                    .with_public_raw("keys/id_token.pub"),
            ),
            (
                key_id::TMP,
                KeyFile::new()
                    .with_private_raw("keys/tmp_token.key")
                    .with_public_raw("keys/tmp_token.pub"),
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

    let tenants = DbTenant::find_all(pool).await?;

    let tenant_cache = TenantCache::new();
    tenant_cache.insert(String::new(), TenantId::SERVICE);

    let mut count = 0usize;
    for t in tenants {
        if t.is_deleted || t.id == 0 {
            continue;
        }
        let tid = TenantId::new(t.id as u32);
        tenant_cache.insert(t.subdomain, tid);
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

    let client_ids: HashSet<ClientId> = rows
        .into_iter()
        .map(|(_, id)| ClientId::from_uuid(id))
        .collect();

    tracing::info!(?client_ids, "Allowed clients");

    let allowed_clients = Arc::new(AllowedClients::new(client_ids));

    redis.set(allowed_clients.as_ref()).await?;

    Ok(allowed_clients)
}
