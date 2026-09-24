//! Cache of allowed OAuth2 client_ids.
//!
//! Заполняется при старте из PostgreSQL, живёт в Redis.
//! `mw_ctx_resolver` проверяет, что `client_id` из access-токена в списке.

use std::collections::HashSet;

use grapple_db::redis::{self, FromRedisValue, RedisModel, macros::FromRedisValue};
use lib_protocol::identifiers::ClientId;
use serde::{Deserialize, Serialize};

const REDIS_KEY: &str = "allowed_clients";

#[derive(Debug, Clone, Serialize, Deserialize, FromRedisValue, Default)]
pub struct AllowedClients {
    clients: HashSet<ClientId>,
}

impl AllowedClients {
    pub fn new(clients: HashSet<ClientId>) -> Self {
        Self { clients }
    }

    pub fn is_allowed(&self, client_id: &ClientId) -> bool {
        self.clients.contains(client_id)
    }

    pub fn clients(&self) -> &HashSet<ClientId> {
        &self.clients
    }

    pub fn add(&mut self, client: ClientId) {
        self.clients.insert(client);
    }

    pub fn remove(&mut self, client: &ClientId) {
        self.clients.remove(client);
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
        let c1 = ClientId::now_v7();
        let c2 = ClientId::now_v7();

        assert!(set.is_empty());
        set.add(c1);
        set.add(c2);

        assert_eq!(set.len(), 2);
        assert!(set.is_allowed(&c1));
        assert!(set.is_allowed(&c2));

        set.remove(&c1);
        assert!(!set.is_allowed(&c1));
        assert!(set.is_allowed(&c2));
    }

    #[test]
    fn new_from_hashset() {
        let c1 = ClientId::now_v7();
        let c2 = ClientId::now_v7();
        let set = AllowedClients::new([c1, c2].into_iter().collect());

        assert_eq!(set.len(), 2);
        assert!(set.is_allowed(&c1));
    }
}
