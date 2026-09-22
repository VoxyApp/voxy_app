use std::sync::Arc;

use axum::extract::FromRef;
use lib_web::{
    auth::token::keystore::KeyStore, core::mm::ModelManager, oauth2::tenants::TenantCache,
    state::AppState,
};

use crate::services::{
    ClientService, OAuth2Service, RedisService, SessionService, TokenService, UserService,
};

#[derive(Clone)]
pub struct AuthState {
    /// The shared ModelManager instance used for database and business logic operations.
    pub mm: Arc<ModelManager>,

    pub ks: Arc<KeyStore>,

    pub tenants_cache: TenantCache,

    pub user_service: UserService,
    pub client_service: ClientService,
    pub session_service: SessionService,
    pub token_service: TokenService,
    pub redis_service: RedisService,
    pub oauth2_service: OAuth2Service,
}

impl AppState for AuthState {
    fn model_manager(&self) -> &Arc<ModelManager> {
        &self.mm
    }

    fn key_store(&self) -> &Arc<KeyStore> {
        &self.ks
    }

    fn tenants_cache(&self) -> &TenantCache {
        &self.tenants_cache
    }
}

impl FromRef<AuthState> for TenantCache {
    fn from_ref(state: &AuthState) -> Self {
        state.tenants_cache.clone()
    }
}

impl FromRef<AuthState> for Arc<KeyStore> {
    fn from_ref(state: &AuthState) -> Self {
        state.ks.clone()
    }
}

impl FromRef<AuthState> for Arc<ModelManager> {
    fn from_ref(state: &AuthState) -> Self {
        state.mm.clone()
    }
}

impl FromRef<AuthState> for UserService {
    fn from_ref(state: &AuthState) -> Self {
        state.user_service.clone()
    }
}

impl FromRef<AuthState> for ClientService {
    fn from_ref(state: &AuthState) -> Self {
        state.client_service.clone()
    }
}

impl FromRef<AuthState> for SessionService {
    fn from_ref(state: &AuthState) -> Self {
        state.session_service.clone()
    }
}

impl FromRef<AuthState> for TokenService {
    fn from_ref(state: &AuthState) -> Self {
        state.token_service.clone()
    }
}

impl FromRef<AuthState> for RedisService {
    fn from_ref(state: &AuthState) -> Self {
        state.redis_service.clone()
    }
}

impl FromRef<AuthState> for OAuth2Service {
    fn from_ref(state: &AuthState) -> Self {
        state.oauth2_service.clone()
    }
}
