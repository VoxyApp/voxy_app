//! Voice connection state — the base fields only, for now.
//!
//! When voice grows per-connection data (current room, mute flags, active
//! publishers) it wraps `BaseConnectionState` in its own struct and
//! implements `ConnectionState::base` / `base_mut`.

pub use service_framework::state::{BaseConnectionState as ConnectionState, ConnectionPhase};
