use derive_more::derive::From;
use serde::Serialize;

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
/// Error thown if field empty, but must be provided
pub enum MissingError {
    ClientSecret,
    RedirectUri,
    SessionId,
    CodeVerifier,
    Nonce,
    ResponseType,
    GrantType,
    Username,
    Password,
    UserId,
    Confirmation,
    Prompt,
    Cookie,
    RefreshToken,
    Code,
}

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum SessionError {
    NotFound,
    Expired,
    Revoked,
    Invalidated,
    ConcurrentSessionLimit,
    IpAddressChanged,
    UserAgentChanged,
    DeviceChanged,
    GeographicAnomaly,
    TooManyFailedAttempts,
    SuspiciousActivity,
    ForcedLogout,
    Compromised,
}

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum NotFoundError {
    Client,
    User,
    TokenState,
    AuthorizationCode,
    RefreshToken,
    Session,
    Confirmation,
}

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum AuthorizeError {
    LoginRequired,
    ConsentRequired,
    ClientIsDeactivated,
    RedirectUriNotAllowed,
    StateAlreadyExists,
    ConfirmationRequired,
    TemporaryTokenNotAllowed,
    InsufficientPermissions,
    InsufficientClientPermissions,
    InsufficientUserPermissions,
    NoPermissions,
    InvalidState,
    StateExpired,

    TenantNotFound,

    InvalidTenant,

    UserNotBelongToTenant,
}

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum MatchingError {
    RedirectUriNotMatching,
    ClientIdNotMatching,
    ResponseTypeNotMatching,
    CodeChallengeNotMatching,
    CodeChallengeMethodNotMatching,
    UserIdNotMatching,
    TenantIdNotMatching,
}

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum ConfirmationError {
    StateExpired,
    ConsentDenied,
}

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum TokenError {
    ClientNotPrivate,
    ClientSecretNotSet,
    RefreshTokenExpired,
    RefreshTokenRevoked,
    InvalidCodeVerifier,
    UserDeactivated,
    UserDeleted,
    InvalidCode,
    CodeExpired,
    InvalidVerifier,
    ClientNotFound,
    ClientDeactivated,
    InvalidRefreshToken,
    StateExpired,
}

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum FormatError {
    InvalidRedirectUri,
    ClientSecretDecode,
    ClientSecretInvalidLength,
    CodeChallengeDecode,
    CodeChallengeInvalidLength,
    CodeVerifierDecode,
    CodeVerifierInvalidLength,
    CodeDecode,
    CodeInvalidLength,
    StateDecode,
    StateInvalidLength,
    NonceDecode,
    NonceInvalidLength,
    InvalidSecretLength,
    InvalidSecret,
    MissingAuthSecret,
    InvalidAuthSecret,
    MissingTokenSecret,
    InvalidTokenSecret,
}

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum LoginError {
    InvalidUsername,
    InvalidPassword,
    PasswordNotSet,
    TooManyAttempts,
    AccountLocked,
    UserDeactivated,
    UserDeleted,
}

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum SecurityError {
    InvalidSignature,
    TokenExpired,
    TokenMalformed,
    RateLimitExceeded,
    CSRFValidationFailed,
}

#[derive(Debug, Serialize, From, strum_macros::AsRefStr)]
#[allow(unused)]
pub enum RegisterError {
    UsernameAlreadyExists,
    EmailAlreadyExists,
    WeakPassword,
    InvalidEmail,
}
