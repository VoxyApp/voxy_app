//! Compile-time constants for the service.
//!
//! `KeyId` values assigned to each token kind. Must match the files loaded
//! into `KeyStore` in `main.rs`.

/// `KeyId` assigned to each token kind. Must match the files loaded into
/// `KeyStore` during startup.
pub mod key_id {
    use lib_protocol::identifiers::KeyId;

    /// Access token — short-lived, carries perms.
    pub const ACCESS_TOKEN_KEY_ID: u8 = 0;

    /// Refresh token — long-lived, carries refresh secret.
    pub const REFRESH_TOKEN_KEY_ID: u8 = 1;

    /// ID token — OIDC identity.
    pub const ID_TOKEN_KEY_ID: u8 = 2;

    /// CSRF token — very short-lived, binds to session.
    pub const CSRF_TOKEN_KEY_ID: u8 = 3;

    /// Tmp token — reserved for two-step auth flows (not used yet).
    pub const TMP_TOKEN_KEY_ID: u8 = 4;

    pub const ACCESS: KeyId = KeyId(ACCESS_TOKEN_KEY_ID);
    pub const REFRESH: KeyId = KeyId(REFRESH_TOKEN_KEY_ID);
    pub const ID: KeyId = KeyId(ID_TOKEN_KEY_ID);
    pub const CSRF: KeyId = KeyId(CSRF_TOKEN_KEY_ID);
    pub const TMP: KeyId = KeyId(TMP_TOKEN_KEY_ID);
}

pub mod session {
    /// Продление сессии при refresh, если до истечения осталось меньше этого.
    pub const REFRESH_THRESHOLD_SEC: i64 = 7 * 24 * 3600;

    /// Абсолютный потолок жизни сессии, считается от `created_at`.
    pub const MAX_SESSION_LIFETIME_SEC: i64 = 365 * 24 * 3600;
}

pub mod oauth2 {
    /// TTL для tmp token (секунды).
    pub const TMP_TOKEN_TTL_SEC: i64 = 900;

    /// TTL для packed authorize state (секунды).
    pub const AUTHORIZE_STATE_TTL_SEC: i64 = 300;

    /// TTL для cookie `auth_secret` (секунды).
    pub const AUTH_SECRET_TTL_SEC: u64 = 600;

    /// TTL для `TokenSecret` в Redis (секунды).
    pub const CODE_TTL_SEC: u64 = 60;
}
