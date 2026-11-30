//! Auth-related UI state: login, registration, TOTP, profile.
//!
//! Re-exports the canonical types from `data::types` so that all modules
//! use a single definition.

pub use crate::voxy_ui::data::types::{AuthState, UserProfile};

/// Auth sub-store — owns `auth` and `profile` slices of the former god-object.
#[derive(Clone, Debug, Default)]
pub struct AuthStore {
    pub auth: AuthState,
    pub profile: UserProfile,
}
