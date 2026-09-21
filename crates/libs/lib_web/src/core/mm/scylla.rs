use super::ModelManager;
use crate::core::db::ScyllaClient;

use std::sync::Arc;

impl ModelManager {
    pub fn with_scylla(mut self, scylla: Arc<ScyllaClient>) -> Self {
        self.scylla = Some(scylla);
        self
    }

    pub fn scylla(&self) -> Option<Arc<ScyllaClient>> {
        self.scylla.clone()
    }

    pub fn scylla_unwrap(&self) -> Arc<ScyllaClient> {
        self.scylla
            .as_ref()
            .expect("Scylla client not initialized")
            .clone()
    }
}
