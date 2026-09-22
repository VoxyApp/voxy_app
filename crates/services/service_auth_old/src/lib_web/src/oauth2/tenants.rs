use std::{collections::HashMap, sync::Arc};

use lib_protocol::identifiers::TenantId;
use tokio::sync::RwLock;

#[derive(Debug, Clone)]
pub struct TenantCache {
    inner: Arc<RwLock<TenantCacheInner>>,
}

#[derive(Debug, Default)]
struct TenantCacheInner {
    by_subdomain: HashMap<String, TenantId>,
    by_id: HashMap<TenantId, String>,
}

impl TenantCache {
    pub fn from(by_subdomain: HashMap<String, TenantId>, by_id: HashMap<TenantId, String>) -> Self {
        Self {
            inner: Arc::new(RwLock::new(TenantCacheInner {
                by_subdomain,
                by_id,
            })),
        }
    }

    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(TenantCacheInner::default())),
        }
    }

    pub async fn contains_id(&self, id: &TenantId) -> bool {
        let inner = self.inner.read().await;
        inner.by_id.contains_key(id)
    }

    pub async fn contains_subdomain(&self, subdomain: &str) -> bool {
        let inner = self.inner.read().await;
        inner.by_subdomain.contains_key(subdomain)
    }

    pub async fn get_by_id(&self, id: &TenantId) -> Option<String> {
        let inner = self.inner.read().await;
        inner.by_id.get(id).cloned()
    }

    pub async fn get_by_subdomain(&self, subdomain: &str) -> Option<TenantId> {
        let inner = self.inner.read().await;
        inner.by_subdomain.get(subdomain).copied()
    }

    pub async fn insert(&self, subdomain: String, tenant_id: TenantId) {
        let mut inner = self.inner.write().await;
        inner.by_subdomain.insert(subdomain.clone(), tenant_id);
        inner.by_id.insert(tenant_id, subdomain);
    }

    pub async fn remove(&self, subdomain: &str) -> Option<TenantId> {
        let mut inner = self.inner.write().await;
        if let Some(tenant_id) = inner.by_subdomain.remove(subdomain) {
            inner.by_id.remove(&tenant_id);
            Some(tenant_id)
        } else {
            None
        }
    }
}
