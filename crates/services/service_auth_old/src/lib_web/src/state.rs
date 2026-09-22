use std::sync::Arc;

use axum::extract::FromRef;
use lib_auth::token::keystore::KeyStore;

use crate::{core::mm::ModelManager, oauth2::tenants::TenantCache};

/// A trait representing application state that provides access to a ModelManager.
///
/// All application states must implement this trait to ensure they can provide
/// access to the shared ModelManager instance required by middleware and handlers.
pub trait AppState: Clone + Send + Sync + 'static {
    /// Returns a reference to the ModelManager instance.
    ///
    /// # Returns
    ///
    /// A reference to the `Arc<ModelManager>` contained in this state.
    fn model_manager(&self) -> &Arc<ModelManager>;

    fn key_store(&self) -> &Arc<KeyStore>;

    fn tenants_cache(&self) -> &TenantCache;
}

/// The base application state containing the essential ModelManager.
///
/// This is the minimal state required by most middleware and can be used as
/// a foundation for more specialized states.
#[derive(Clone)]
pub struct BaseState {
    /// The shared ModelManager instance used for database and business logic operations.
    pub mm: Arc<ModelManager>,

    pub ks: Arc<KeyStore>,

    pub tenants_cache: TenantCache,
}

impl BaseState {
    pub fn new(mm: Arc<ModelManager>, ks: Arc<KeyStore>, tenants_cache: TenantCache) -> Self {
        Self {
            mm,
            ks,
            tenants_cache,
        }
    }
}

impl AppState for BaseState {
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

impl FromRef<BaseState> for TenantCache {
    fn from_ref(state: &BaseState) -> Self {
        state.tenants_cache.clone()
    }
}

impl FromRef<BaseState> for Arc<KeyStore> {
    fn from_ref(state: &BaseState) -> Self {
        state.ks.clone()
    }
}

impl FromRef<BaseState> for Arc<ModelManager> {
    /// Extracts a clone of the ModelManager from BaseState.
    ///
    /// This implementation allows Axum to automatically extract `Arc<ModelManager>`
    /// from any handler or middleware that uses `State<Arc<ModelManager>>` when
    /// the router has `BaseState` as its state type.
    ///
    /// # Arguments
    ///
    /// * `state` - A reference to the BaseState instance
    ///
    /// # Returns
    ///
    /// A cloned `Arc<ModelManager>` instance
    fn from_ref(state: &BaseState) -> Self {
        state.mm.clone()
    }
}

/*
/// Example of creating a specialized application state with additional fields.
///
/// This pattern allows different services to have their own specific state
/// while maintaining access to the shared ModelManager.
///
/// # Example
///
/// ```
/// #[derive(Clone)]
/// pub struct ServiceAState {
///     /// The base state containing the ModelManager
///     pub base: BaseState,
///     /// Service-specific configuration
///     pub extra_field: String,
/// }
///
/// impl AppState for ServiceAState {
///     fn model_manager(&self) -> &Arc<ModelManager> {
///         &self.base.mm
///     }
/// }
///
/// impl FromRef<ServiceAState> for Arc<ModelManager> {
///     /// Extracts ModelManager from ServiceAState for use in Axum handlers/middleware.
///     ///
///     /// This enables handlers to use `State<Arc<ModelManager>>` even when
///     /// the router state is `ServiceAState`.
///     fn from_ref(state: &ServiceAState) -> Self {
///         state.base.mm.clone()
///     }
/// }
///
/// // Usage in router setup:
/// // let service_state = ServiceAState {
/// //     base: BaseState { mm: mm.clone() },
/// //     extra_field: "config_value".to_string(),
/// // };
/// //
/// // Router::new()
/// //     .route("/service-a/endpoint", get(handler))
/// //     .with_state(service_state)
/// //     .layer(middleware::from_fn_with_state(service_state, mw_ctx_resolver))
/// ```
///
/// # Handler Example
///
/// ```
/// // This handler works with both BaseState and ServiceAState
/// async fn handler(
///     State(mm): State<Arc<ModelManager>>, // Extracted via FromRef
///     State(state): State<ServiceAState>,   // Full state access
/// ) -> impl IntoResponse {
///     // Use mm for database operations
///     // Use state.extra_field for service-specific logic
/// }
/// ```
 */
