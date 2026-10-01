//! Cache of allowed OAuth2 client_ids.

use dashmap::DashSet;
use lib_protocol::identifiers::{ClientId, TenantId};
use std::{collections::HashSet, sync::Arc};

#[derive(Debug, Default)]
struct ClientsCacheInner {
    clients: DashSet<(TenantId, ClientId)>,
}

#[derive(Debug, Clone, Default)]
pub struct ClientsCache {
    inner: Arc<ClientsCacheInner>,
}

impl ClientsCache {
    pub fn new(clients: DashSet<(TenantId, ClientId)>) -> Self {
        Self {
            inner: Arc::new(ClientsCacheInner { clients }),
        }
    }

    pub fn is_allowed(&self, tenant_id: TenantId, client_id: ClientId) -> bool {
        self.inner.clients.contains(&(tenant_id, client_id))
    }

    pub fn clients(&self) -> &DashSet<(TenantId, ClientId)> {
        &self.inner.clients
    }

    pub fn add(&self, tenant_id: TenantId, client: ClientId) {
        self.inner.clients.insert((tenant_id, client));
    }

    pub fn remove(&self, tenant_id: TenantId, client: ClientId) {
        self.inner.clients.remove(&(tenant_id, client));
    }

    pub fn len(&self) -> usize {
        self.inner.clients.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.clients.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_protocol::identifiers::IdUuid;

    #[test]
    fn add_remove_contains() {
        let mut set = ClientsCache::default();
        let tenant_id = TenantId::new(3);
        let c1 = ClientId::now_v7();
        let c2 = ClientId::now_v7();

        assert!(set.is_empty());
        set.add(tenant_id, c1);
        set.add(tenant_id, c2);

        assert_eq!(set.len(), 2);
        assert!(set.is_allowed(tenant_id, c1));
        assert!(set.is_allowed(tenant_id, c2));

        set.remove(tenant_id, c1);
        assert!(!set.is_allowed(tenant_id, c1));
        assert!(set.is_allowed(tenant_id, c2));
    }

    #[test]
    fn add_remove_contains_cross_tenant() {
        let mut set = ClientsCache::default();

        let ta = TenantId::new(3);
        let tb = TenantId::new(4);

        // Один и тот же client_id в разных тенантах — две разные записи.
        let c1 = ClientId::now_v7();
        let c2 = ClientId::now_v7();

        set.add(ta, c1);
        set.add(ta, c2);
        set.add(tb, c1); // тот же client_id, другой тенант

        assert_eq!(set.len(), 3);

        // Оба c1 «разрешены» — каждый в своём тенанте.
        assert!(set.is_allowed(ta, c1));
        assert!(set.is_allowed(tb, c1));
        assert!(set.is_allowed(ta, c2));

        // А вот c2 в тенанте tb — нет.
        assert!(!set.is_allowed(tb, c2));

        // Удаляем c1 только из ta — запись в tb должна остаться.
        set.remove(ta, c1);

        assert!(!set.is_allowed(ta, c1), "c1 removed from ta");
        assert!(set.is_allowed(tb, c1), "c1 still allowed in tb");
        assert!(set.is_allowed(ta, c2), "c2 untouched");
        assert_eq!(set.len(), 2);

        // Удаляем c1 из tb — теперь нигде нет.
        set.remove(tb, c1);

        assert!(!set.is_allowed(ta, c1));
        assert!(!set.is_allowed(tb, c1));
        assert_eq!(set.len(), 1);

        // Идемпотентность: повторное удаление — no-op.
        set.remove(tb, c1);
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn add_is_idempotent_within_tenant() {
        let mut set = ClientsCache::default();
        let t = TenantId::new(3);
        let c = ClientId::now_v7();

        set.add(t, c);
        set.add(t, c);

        assert_eq!(set.len(), 1);
        assert!(set.is_allowed(t, c));
    }

    #[test]
    fn new_from_hashset() {
        let tenant_id = TenantId::new(3);

        let c1 = ClientId::now_v7();
        let c2 = ClientId::now_v7();
        let set = ClientsCache::new([(tenant_id, c1), (tenant_id, c2)].into_iter().collect());

        assert_eq!(set.len(), 2);
        assert!(set.is_allowed(tenant_id, c1));
    }
}
