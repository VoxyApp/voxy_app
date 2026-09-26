//! In-memory tenant cache.
//!
//! Заполняется один раз при старте из PostgreSQL. Используется
//! `tenant_middleware` для резолва `X-Tenant-Id` → `TenantId`.

use std::collections::HashMap;
use std::sync::Arc;

use dashmap::DashMap;
use dashmap::mapref::one::Ref;
use lib_protocol::identifiers::TenantId;
use tokio::sync::RwLock;
use tracing::debug;

#[derive(Debug, Clone, Default)]
pub struct TenantCache {
    inner: Arc<TenantCacheInner>,
}

#[derive(Debug, Default)]
struct TenantCacheInner {
    by_subdomain: DashMap<String, TenantId>,
    by_id: DashMap<TenantId, String>,
}

impl TenantCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from(by_subdomain: DashMap<String, TenantId>, by_id: DashMap<TenantId, String>) -> Self {
        Self {
            inner: Arc::new(TenantCacheInner {
                by_subdomain,
                by_id,
            }),
        }
    }

    pub fn contains_id(&self, id: &TenantId) -> bool {
        self.inner.by_id.contains_key(id)
    }

    pub fn contains_subdomain(&self, subdomain: &str) -> bool {
        self.inner.by_subdomain.contains_key(subdomain)
    }

    pub fn get_by_id<'a>(&'a self, id: &TenantId) -> Option<Ref<'a, TenantId, String>> {
        self.inner.by_id.get(id)
    }

    pub fn get_by_subdomain(&self, subdomain: &str) -> Option<TenantId> {
        self.inner.by_subdomain.get(subdomain).map(|v| *v)
    }

    pub fn insert(&self, subdomain: String, tenant_id: TenantId) {
        self.inner.by_subdomain.insert(subdomain.clone(), tenant_id);
        self.inner.by_id.insert(tenant_id, subdomain);
    }

    pub fn remove(&self, subdomain: &str) -> Option<TenantId> {
        let (_, tenant_id) = self.inner.by_subdomain.remove(subdomain)?;
        self.inner.by_id.remove(&tenant_id);
        Some(tenant_id)
    }

    pub fn len(&self) -> usize {
        self.inner.by_subdomain.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Логирует содержимое кэша (debug).
    pub async fn log_summary(&self) {
        debug!(
            subdomains = self.inner.by_subdomain.len(),
            ids = self.inner.by_id.len(),
            "TenantCache loaded"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_protocol::identifiers::TenantId;

    #[test]
    fn insert_and_lookup() {
        let cache = TenantCache::new();
        cache.insert("acme".into(), TenantId::new(1));

        assert!(cache.contains_subdomain("acme"));
        assert!(cache.contains_id(&TenantId::new(1)));
        assert_eq!(cache.get_by_subdomain("acme"), Some(TenantId::new(1)));
        assert_eq!(
            cache
                .get_by_id(&TenantId::new(1))
                .as_deref()
                .map(|v| v.as_str()),
            Some("acme")
        );
    }

    #[test]
    fn remove_clears_both_directions() {
        let cache = TenantCache::new();
        cache.insert("acme".into(), TenantId::new(1));

        assert_eq!(cache.remove("acme"), Some(TenantId::new(1)));
        assert!(!cache.contains_subdomain("acme"));
        assert!(!cache.contains_id(&TenantId::new(1)));
    }

    #[test]
    fn from_prebuilt_maps() {
        let mut by_sub = DashMap::new();
        let mut by_id = DashMap::new();
        by_sub.insert("acme".into(), TenantId::new(1));
        by_id.insert(TenantId::new(1), "acme".into());

        let cache = TenantCache::from(by_sub, by_id);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.get_by_subdomain("acme"), Some(TenantId::new(1)));
    }

    #[test]
    fn empty_cache() {
        let cache = TenantCache::new();
        assert!(cache.is_empty());
        assert_eq!(cache.len(), 0);
        assert!(cache.get_by_subdomain("x").is_none());
    }

    #[test]
    fn missing_lookups_return_none() {
        let cache = TenantCache::new();
        assert!(cache.get_by_subdomain("nope").is_none());
        assert!(cache.get_by_id(&TenantId::new(42)).is_none());
    }
}
