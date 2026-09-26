//! Client-facing error taxonomy.
//!
//! Контракт с клиентами. Имена вариантов в SCREAMING_SNAKE_CASE,
//! сериализуются через `#[serde(tag = "message")]` в поле `error.message`.
//!
//! Клиент видит только этот уровень. Внутренние цепочки (`Error::OAuth2(...)`,
//! `lib_auth::Error::Token(...)`) остаются в логах через `RequestLogLine::error_data`.

use lib_protocol::identifiers::Uuid;
use serde::Serialize;
use validator::ValidationErrors;

#[derive(Debug, Serialize, strum_macros::AsRefStr)]
#[serde(tag = "message", content = "detail")]
#[allow(non_camel_case_types)]
#[allow(unused)]
pub enum ClientError {
    // ==================== AUTH ====================
    NO_AUTH,
    ENTITY_NOT_FOUND { entity: &'static str, id: Uuid },
    SERVICE_ERROR,
    COOKIE_EMPTY,

    // ==================== /login ====================
    LOGIN_FAIL,
    USER_DELETED,
    USER_DEACTIVATED,
    INVALID_USERNAME,
    INVALID_PASSWORD,
    PASSWORD_NOT_SET,
    TOO_MANY_ATTEMPTS,
    ACCOUNT_LOCKED,
    USER_NOT_FOUND,

    // ==================== /authorize ====================
    LOGIN_REQUIRED,
    CONSENT_REQUIRED,
    CLIENT_DEACTIVATED,
    CLIENT_NOT_FOUND,
    STATE_NOT_FOUND,
    REDIRECT_URI_NOT_ALLOWED,
    STATE_ALREADY_EXISTS,
    CONFIRMATION_REQUIRED,
    CONFIRMATION_NOT_FOUND,
    STATE_EXPIRED,
    CONSENT_DENIED,
    INVALID_STATE,
    TEMPORARY_TOKEN_NOT_ALLOWED,

    // ==================== /token ====================
    CLIENT_NOT_INITIALIZED { field: &'static str },
    CLIENT_NOT_PRIVATE,
    REFRESH_TOKEN_EXPIRED,
    REFRESH_TOKEN_REVOKED,
    INVALID_CODE_VERIFIER,
    TOKEN_STATE_NOT_FOUND,
    AUTHORIZATION_CODE_NOT_FOUND,
    REFRESH_TOKEN_NOT_FOUND,
    REFRESH_TOKEN_MISSING,
    PAYLOAD_INVALID,
    INVALID_CODE,
    CODE_EXPIRED,
    INVALID_REFRESH_TOKEN,

    // ==================== SESSIONS ====================
    SESSION_NOT_FOUND,
    SESSION_EXPIRED,
    SESSION_REVOKED,
    SESSION_INVALIDATED,
    CONCURRENT_SESSION_LIMIT,
    IP_ADDRESS_CHANGED,
    USER_AGENT_CHANGED,
    DEVICE_CHANGED,
    GEOGRAPHIC_ANOMALY,
    TOO_MANY_FAILED_ATTEMPTS,
    SUSPICIOUS_ACTIVITY,
    FORCED_LOGOUT,
    SESSION_COMPROMISED,

    // ==================== PERMISSIONS ====================
    INSUFFICIENT_PERMISSIONS,
    INSUFFICIENT_CLIENT_PERMISSIONS,
    INSUFFICIENT_USER_PERMISSIONS,
    NO_PERMISSIONS,

    // ==================== TENANT ====================
    TENANT_NOT_FOUND,
    INVALID_TENANT,
    USER_NOT_BELONG_TO_TENANT,

    // ==================== MATCHING ====================
    REDIRECT_URI_NOT_MATCHING,
    CLIENT_ID_NOT_MATCHING,
    RESPONSE_TYPE_NOT_MATCHING,
    CODE_CHALLENGE_NOT_MATCHING,
    CODE_CHALLENGE_METHOD_NOT_MATCHING,
    USER_ID_NOT_MATCHING,
    TENANT_ID_NOT_MATCHING,

    // ==================== MISSING ====================
    CLIENT_ID_MISSING,
    CLIENT_SECRET_MISSING,
    REDIRECT_URI_MISSING,
    SESSION_ID_MISSING,
    STATE_MISSING,
    CODE_MISSING,
    CODE_VERIFIER_MISSING,
    CODE_CHALLENGE_MISSING,
    CODE_CHALLENGE_METHOD_MISSING,
    NONCE_MISSING,
    RESPONSE_TYPE_MISSING,
    GRANT_TYPE_MISSING,
    USERNAME_MISSING,
    PASSWORD_MISSING,
    USER_ID_MISSING,
    CONFIRMATION_MISSING,
    PROMPT_MISSING,
    COOKIE_MISSING,

    // ==================== SECURITY ====================
    INVALID_SIGNATURE,
    TOKEN_EXPIRED,
    TOKEN_MALFORMED,
    RATE_LIMIT_EXCEEDED,
    CSRF_VALIDATION_FAILED,

    // ==================== REGISTER ====================
    USERNAME_ALREADY_EXISTS,
    EMAIL_ALREADY_EXISTS,
    WEAK_PASSWORD,
    INVALID_EMAIL,

    // ==================== FORMAT ====================
    CODE_CHALLENGE_FORMAT,
    NONCE_FORMAT,
    STATE_FORMAT,
    CODE_VERIFIER_FORMAT,
    CODE_FORMAT,
    COOKIE_SECRET_FORMAT,
    REDIRECT_URI_FORMAT,
    CLIENT_SECRET_FORMAT,

    // ==================== VALIDATION ====================
    VALIDATION_FAIL { errors: ValidationErrors },

    // ==================== INTERNAL ====================
    INTERNAL_SERVER_ERROR,
}
