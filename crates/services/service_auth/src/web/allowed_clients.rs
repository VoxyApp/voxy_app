//! Cache of allowed OAuth2 client_ids.
//!
//! Заполняется при старте из PostgreSQL, живёт в Redis.
//! `mw_ctx_resolver` проверяет, что `client_id` из access-токена в списке.

use std::collections::HashSet;

use grapple_db::redis::{self, FromRedisValue, RedisModel, macros::FromRedisValue};
use lib_protocol::identifiers::{ClientId, TenantId};
use serde::{Deserialize, Serialize};

const REDIS_KEY: &str = "allowed_clients";

#[derive(Debug, Clone, Serialize, Deserialize, FromRedisValue, Default)]
pub struct AllowedClients {
    clients: HashSet<(TenantId, ClientId)>,
}

impl AllowedClients {
    pub fn new(clients: HashSet<(TenantId, ClientId)>) -> Self {
        Self { clients }
    }

    pub fn is_allowed(&self, tenant_id: TenantId, client_id: ClientId) -> bool {
        self.clients.contains(&(tenant_id, client_id))
    }

    pub fn clients(&self) -> &HashSet<(TenantId, ClientId)> {
        &self.clients
    }

    pub fn add(&mut self, tenant_id: TenantId, client: ClientId) {
        self.clients.insert((tenant_id, client));
    }

    pub fn remove(&mut self, tenant_id: TenantId, client: ClientId) {
        self.clients.remove(&(tenant_id, client));
    }

    pub fn len(&self) -> usize {
        self.clients.len()
    }

    pub fn is_empty(&self) -> bool {
        self.clients.is_empty()
    }
}

impl RedisModel for AllowedClients {
    type Key = &'static str;
    type Value = String;

    fn key(&self) -> redis::Result<Self::Key> {
        Ok(REDIS_KEY)
    }

    fn key_ref(&self) -> &Self::Key {
        &REDIS_KEY
    }

    fn value_ref(&self) -> &Self::Value {
        unimplemented!("AllowedClients uses FromRedisValue, not value_ref")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_protocol::identifiers::IdUuid;

    #[test]
    fn add_remove_contains() {
        let mut set = AllowedClients::default();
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
        let mut set = AllowedClients::default();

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
        let mut set = AllowedClients::default();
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
        let set = AllowedClients::new([(tenant_id, c1), (tenant_id, c2)].into_iter().collect());

        assert_eq!(set.len(), 2);
        assert!(set.is_allowed(tenant_id, c1));
    }
}
