//! In-memory tenant cache.
//!
//! Заполняется один раз при старте из PostgreSQL. Используется
//! `tenant_middleware` для резолва `X-Tenant-Id` → `TenantId`.

use std::collections::HashMap;
use std::sync::Arc;

use lib_protocol::identifiers::TenantId;
use tokio::sync::RwLock;
use tracing::debug;

#[derive(Debug, Clone, Default)]
pub struct TenantCache {
    inner: Arc<RwLock<TenantCacheInner>>,
}

#[derive(Debug, Default)]
struct TenantCacheInner {
    by_subdomain: HashMap<String, TenantId>,
    by_id: HashMap<TenantId, String>,
}

impl TenantCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from(by_subdomain: HashMap<String, TenantId>, by_id: HashMap<TenantId, String>) -> Self {
        Self {
            inner: Arc::new(RwLock::new(TenantCacheInner {
                by_subdomain,
                by_id,
            })),
        }
    }

    pub async fn contains_id(&self, id: &TenantId) -> bool {
        self.inner.read().await.by_id.contains_key(id)
    }

    pub async fn contains_subdomain(&self, subdomain: &str) -> bool {
        self.inner.read().await.by_subdomain.contains_key(subdomain)
    }

    pub async fn get_by_id(&self, id: &TenantId) -> Option<String> {
        self.inner.read().await.by_id.get(id).cloned()
    }

    pub async fn get_by_subdomain(&self, subdomain: &str) -> Option<TenantId> {
        self.inner.read().await.by_subdomain.get(subdomain).copied()
    }

    pub async fn insert(&self, subdomain: String, tenant_id: TenantId) {
        let mut inner = self.inner.write().await;
        inner.by_subdomain.insert(subdomain.clone(), tenant_id);
        inner.by_id.insert(tenant_id, subdomain);
    }

    pub async fn remove(&self, subdomain: &str) -> Option<TenantId> {
        let mut inner = self.inner.write().await;
        let tenant_id = inner.by_subdomain.remove(subdomain)?;
        inner.by_id.remove(&tenant_id);
        Some(tenant_id)
    }

    pub async fn len(&self) -> usize {
        self.inner.read().await.by_subdomain.len()
    }

    pub async fn is_empty(&self) -> bool {
        self.len().await == 0
    }

    /// Логирует содержимое кэша (debug).
    pub async fn log_summary(&self) {
        let inner = self.inner.read().await;
        debug!(
            subdomains = inner.by_subdomain.len(),
            ids = inner.by_id.len(),
            "TenantCache loaded"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_protocol::identifiers::TenantId;

    #[tokio::test]
    async fn insert_and_lookup() {
        let cache = TenantCache::new();
        cache.insert("acme".into(), TenantId::new(1)).await;

        assert!(cache.contains_subdomain("acme").await);
        assert!(cache.contains_id(&TenantId::new(1)).await);
        assert_eq!(cache.get_by_subdomain("acme").await, Some(TenantId::new(1)));
        assert_eq!(
            cache.get_by_id(&TenantId::new(1)).await,
            Some("acme".into())
        );
    }

    #[tokio::test]
    async fn remove_clears_both_directions() {
        let cache = TenantCache::new();
        cache.insert("acme".into(), TenantId::new(1)).await;

        assert_eq!(cache.remove("acme").await, Some(TenantId::new(1)));
        assert!(!cache.contains_subdomain("acme").await);
        assert!(!cache.contains_id(&TenantId::new(1)).await);
    }

    #[tokio::test]
    async fn from_prebuilt_maps() {
        let mut by_sub = HashMap::new();
        let mut by_id = HashMap::new();
        by_sub.insert("acme".into(), TenantId::new(1));
        by_id.insert(TenantId::new(1), "acme".into());

        let cache = TenantCache::from(by_sub, by_id);
        assert_eq!(cache.len().await, 1);
        assert_eq!(cache.get_by_subdomain("acme").await, Some(TenantId::new(1)));
    }
}
