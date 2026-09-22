use axum::http::StatusCode;

use crate::{error::IntoClientError, log::ClientError};
use lib_auth::errors::{
    AuthorizeError, ConfirmationError, FormatError, LoginError, MatchingError, MissingError,
    NotFoundError, RegisterError, SecurityError, SessionError, TokenError,
};
use lib_auth::Error;

// region:    --- NotFoundError

impl IntoClientError for NotFoundError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            NotFoundError::Client => (StatusCode::BAD_REQUEST, ClientError::CLIENT_NOT_FOUND),
            NotFoundError::Confirmation => {
                (StatusCode::NOT_FOUND, ClientError::CONFIRMATION_NOT_FOUND)
            }
            NotFoundError::User => (StatusCode::NOT_FOUND, ClientError::USER_NOT_FOUND),
            NotFoundError::TokenState => {
                (StatusCode::NOT_FOUND, ClientError::TOKEN_STATE_NOT_FOUND)
            }
            NotFoundError::AuthorizationCode => (
                StatusCode::NOT_FOUND,
                ClientError::AUTHORIZATION_CODE_NOT_FOUND,
            ),
            NotFoundError::RefreshToken => {
                (StatusCode::NOT_FOUND, ClientError::REFRESH_TOKEN_NOT_FOUND)
            }
            NotFoundError::Session => (StatusCode::NOT_FOUND, ClientError::SESSION_NOT_FOUND),
        }
    }
}

// endregion: --- NotFoundError

// region:    --- AuthorizeError

impl IntoClientError for AuthorizeError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            AuthorizeError::ClientIsDeactivated => {
                (StatusCode::FORBIDDEN, ClientError::CLIENT_DEACTIVATED)
            }
            AuthorizeError::RedirectUriNotAllowed => {
                (StatusCode::FORBIDDEN, ClientError::REDIRECT_URI_NOT_ALLOWED)
            }
            AuthorizeError::StateAlreadyExists => {
                (StatusCode::CONFLICT, ClientError::STATE_ALREADY_EXISTS)
            }
            AuthorizeError::ConfirmationRequired => {
                (StatusCode::FORBIDDEN, ClientError::CONFIRMATION_REQUIRED)
            }
            AuthorizeError::TemporaryTokenNotAllowed => (
                StatusCode::FORBIDDEN,
                ClientError::TEMPORARY_TOKEN_NOT_ALLOWED,
            ),
            AuthorizeError::InsufficientPermissions => {
                (StatusCode::FORBIDDEN, ClientError::INSUFFICIENT_PERMISSIONS)
            }
            AuthorizeError::InsufficientClientPermissions => (
                StatusCode::FORBIDDEN,
                ClientError::INSUFFICIENT_CLIENT_PERMISSIONS,
            ),
            AuthorizeError::InsufficientUserPermissions => (
                StatusCode::FORBIDDEN,
                ClientError::INSUFFICIENT_USER_PERMISSIONS,
            ),
            AuthorizeError::NoPermissions => (StatusCode::FORBIDDEN, ClientError::NO_PERMISSIONS),
            AuthorizeError::InvalidState => (StatusCode::BAD_REQUEST, ClientError::INVALID_STATE),
            AuthorizeError::StateExpired => (StatusCode::BAD_REQUEST, ClientError::STATE_EXPIRED),
            AuthorizeError::TenantNotFound => {
                (StatusCode::NOT_FOUND, ClientError::TENANT_NOT_FOUND)
            }
            AuthorizeError::InvalidTenant => (StatusCode::BAD_REQUEST, ClientError::INVALID_TENANT),
            AuthorizeError::UserNotBelongToTenant => (
                StatusCode::FORBIDDEN,
                ClientError::USER_NOT_BELONG_TO_TENANT,
            ),
        }
    }
}

// endregion: --- AuthorizeError

// region:    --- ConfirmationError

impl IntoClientError for ConfirmationError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            ConfirmationError::StateExpired => {
                (StatusCode::BAD_REQUEST, ClientError::STATE_EXPIRED)
            }
            ConfirmationError::ConsentDenied => {
                (StatusCode::FORBIDDEN, ClientError::CONSENT_DENIED)
            }
        }
    }
}

// endregion: --- ConfirmationError

// region:    --- LoginError

impl IntoClientError for LoginError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            LoginError::InvalidUsername => (StatusCode::BAD_REQUEST, ClientError::INVALID_USERNAME),
            LoginError::InvalidPassword => (StatusCode::FORBIDDEN, ClientError::INVALID_PASSWORD),
            LoginError::PasswordNotSet => (StatusCode::BAD_REQUEST, ClientError::PASSWORD_NOT_SET),
            LoginError::UserDeactivated => (StatusCode::FORBIDDEN, ClientError::USER_DEACTIVATED),
            LoginError::UserDeleted => (StatusCode::NOT_FOUND, ClientError::USER_DELETED),
            LoginError::TooManyAttempts => (
                StatusCode::TOO_MANY_REQUESTS,
                ClientError::TOO_MANY_ATTEMPTS,
            ),
            LoginError::AccountLocked => (StatusCode::FORBIDDEN, ClientError::ACCOUNT_LOCKED),
        }
    }
}

// endregion: --- LoginError

// region:    --- TokenError

impl IntoClientError for TokenError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            TokenError::ClientNotFound => (StatusCode::UNAUTHORIZED, ClientError::CLIENT_NOT_FOUND),
            TokenError::ClientDeactivated => {
                (StatusCode::FORBIDDEN, ClientError::CLIENT_DEACTIVATED)
            }
            TokenError::ClientNotPrivate => {
                (StatusCode::FORBIDDEN, ClientError::CLIENT_NOT_PRIVATE)
            }
            TokenError::ClientSecretNotSet => (
                StatusCode::FORBIDDEN,
                ClientError::CLIENT_NOT_INITIALIZED {
                    field: "client_secret",
                },
            ),
            TokenError::InvalidCode => (StatusCode::BAD_REQUEST, ClientError::INVALID_CODE),
            TokenError::CodeExpired => (StatusCode::BAD_REQUEST, ClientError::CODE_EXPIRED),
            TokenError::InvalidCodeVerifier => {
                (StatusCode::BAD_REQUEST, ClientError::INVALID_CODE_VERIFIER)
            }
            TokenError::InvalidVerifier => {
                (StatusCode::BAD_REQUEST, ClientError::INVALID_CODE_VERIFIER)
            }
            TokenError::InvalidRefreshToken => {
                (StatusCode::UNAUTHORIZED, ClientError::INVALID_REFRESH_TOKEN)
            }
            TokenError::RefreshTokenExpired => {
                (StatusCode::FORBIDDEN, ClientError::REFRESH_TOKEN_EXPIRED)
            }
            TokenError::RefreshTokenRevoked => {
                (StatusCode::FORBIDDEN, ClientError::REFRESH_TOKEN_REVOKED)
            }
            TokenError::UserDeactivated => (StatusCode::FORBIDDEN, ClientError::USER_DEACTIVATED),
            TokenError::UserDeleted => (StatusCode::NOT_FOUND, ClientError::USER_DELETED),
            TokenError::StateExpired => (StatusCode::BAD_REQUEST, ClientError::STATE_EXPIRED),
        }
    }
}

// endregion: --- TokenError

// region:    --- MatchingError

impl IntoClientError for MatchingError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            MatchingError::RedirectUriNotMatching => (
                StatusCode::BAD_REQUEST,
                ClientError::REDIRECT_URI_NOT_MATCHING,
            ),
            MatchingError::ClientIdNotMatching => {
                (StatusCode::BAD_REQUEST, ClientError::CLIENT_ID_NOT_MATCHING)
            }
            MatchingError::ResponseTypeNotMatching => (
                StatusCode::BAD_REQUEST,
                ClientError::RESPONSE_TYPE_NOT_MATCHING,
            ),
            MatchingError::CodeChallengeNotMatching => (
                StatusCode::BAD_REQUEST,
                ClientError::CODE_CHALLENGE_NOT_MATCHING,
            ),
            MatchingError::CodeChallengeMethodNotMatching => (
                StatusCode::BAD_REQUEST,
                ClientError::CODE_CHALLENGE_METHOD_NOT_MATCHING,
            ),
            MatchingError::UserIdNotMatching => {
                (StatusCode::BAD_REQUEST, ClientError::USER_ID_NOT_MATCHING)
            }
            MatchingError::TenantIdNotMatching => {
                (StatusCode::BAD_REQUEST, ClientError::TENANT_ID_NOT_MATCHING)
            }
        }
    }
}

// endregion: --- MatchingError

// region:    --- SessionError

impl IntoClientError for SessionError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            SessionError::Expired => (StatusCode::FORBIDDEN, ClientError::SESSION_EXPIRED),
            SessionError::Revoked => (StatusCode::FORBIDDEN, ClientError::SESSION_REVOKED),
            SessionError::Invalidated => (StatusCode::FORBIDDEN, ClientError::SESSION_INVALIDATED),
            SessionError::ConcurrentSessionLimit => {
                (StatusCode::FORBIDDEN, ClientError::CONCURRENT_SESSION_LIMIT)
            }
            SessionError::IpAddressChanged => {
                (StatusCode::FORBIDDEN, ClientError::IP_ADDRESS_CHANGED)
            }
            SessionError::UserAgentChanged => {
                (StatusCode::FORBIDDEN, ClientError::USER_AGENT_CHANGED)
            }
            SessionError::DeviceChanged => (StatusCode::FORBIDDEN, ClientError::DEVICE_CHANGED),
            SessionError::GeographicAnomaly => {
                (StatusCode::FORBIDDEN, ClientError::GEOGRAPHIC_ANOMALY)
            }
            SessionError::TooManyFailedAttempts => {
                (StatusCode::FORBIDDEN, ClientError::TOO_MANY_FAILED_ATTEMPTS)
            }
            SessionError::SuspiciousActivity => {
                (StatusCode::FORBIDDEN, ClientError::SUSPICIOUS_ACTIVITY)
            }
            SessionError::ForcedLogout => (StatusCode::FORBIDDEN, ClientError::FORCED_LOGOUT),
            SessionError::Compromised => {
                (StatusCode::UNAUTHORIZED, ClientError::SESSION_COMPROMISED)
            }
        }
    }
}

// endregion: --- SessionError

// region:    --- MissingError

impl IntoClientError for MissingError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            MissingError::ClientSecret => {
                (StatusCode::BAD_REQUEST, ClientError::CLIENT_SECRET_MISSING)
            }
            MissingError::RedirectUri => {
                (StatusCode::BAD_REQUEST, ClientError::REDIRECT_URI_MISSING)
            }
            MissingError::SessionId => (StatusCode::BAD_REQUEST, ClientError::SESSION_ID_MISSING),
            MissingError::CodeVerifier => {
                (StatusCode::BAD_REQUEST, ClientError::CODE_VERIFIER_MISSING)
            }
            MissingError::Nonce => (StatusCode::BAD_REQUEST, ClientError::NONCE_MISSING),
            MissingError::ResponseType => {
                (StatusCode::BAD_REQUEST, ClientError::RESPONSE_TYPE_MISSING)
            }
            MissingError::GrantType => (StatusCode::BAD_REQUEST, ClientError::GRANT_TYPE_MISSING),
            MissingError::Username => (StatusCode::BAD_REQUEST, ClientError::USERNAME_MISSING),
            MissingError::Password => (StatusCode::BAD_REQUEST, ClientError::PASSWORD_MISSING),
            MissingError::UserId => (StatusCode::BAD_REQUEST, ClientError::USER_ID_MISSING),
            MissingError::Confirmation => {
                (StatusCode::BAD_REQUEST, ClientError::CONFIRMATION_MISSING)
            }
            MissingError::Prompt => (StatusCode::BAD_REQUEST, ClientError::PROMPT_MISSING),
            MissingError::Cookie => (StatusCode::BAD_REQUEST, ClientError::COOKIE_MISSING),
            MissingError::RefreshToken => {
                (StatusCode::BAD_REQUEST, ClientError::REFRESH_TOKEN_MISSING)
            }
            MissingError::Code => (StatusCode::BAD_REQUEST, ClientError::CODE_MISSING),
        }
    }
}

// endregion: --- MissingError

// region:    --- SecurityError

impl IntoClientError for SecurityError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            SecurityError::InvalidSignature => {
                (StatusCode::FORBIDDEN, ClientError::INVALID_SIGNATURE)
            }
            SecurityError::TokenExpired => (StatusCode::FORBIDDEN, ClientError::TOKEN_EXPIRED),
            SecurityError::TokenMalformed => {
                (StatusCode::BAD_REQUEST, ClientError::TOKEN_MALFORMED)
            }
            SecurityError::RateLimitExceeded => (
                StatusCode::TOO_MANY_REQUESTS,
                ClientError::RATE_LIMIT_EXCEEDED,
            ),
            SecurityError::CSRFValidationFailed => {
                (StatusCode::FORBIDDEN, ClientError::CSRF_VALIDATION_FAILED)
            }
        }
    }
}

// endregion: --- SecurityError

// region:    --- RegisterError

impl IntoClientError for RegisterError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            RegisterError::UsernameAlreadyExists => {
                (StatusCode::CONFLICT, ClientError::USERNAME_ALREADY_EXISTS)
            }
            RegisterError::EmailAlreadyExists => {
                (StatusCode::CONFLICT, ClientError::EMAIL_ALREADY_EXISTS)
            }
            RegisterError::WeakPassword => (StatusCode::BAD_REQUEST, ClientError::WEAK_PASSWORD),
            RegisterError::InvalidEmail => (StatusCode::BAD_REQUEST, ClientError::INVALID_EMAIL),
        }
    }
}

impl IntoClientError for FormatError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            FormatError::InvalidRedirectUri => {
                (StatusCode::BAD_REQUEST, ClientError::REDIRECT_URI_FORMAT)
            }
            FormatError::ClientSecretDecode => {
                (StatusCode::BAD_REQUEST, ClientError::CLIENT_SECRET_FORMAT)
            }
            FormatError::ClientSecretInvalidLength => {
                (StatusCode::BAD_REQUEST, ClientError::CLIENT_SECRET_FORMAT)
            }
            FormatError::CodeChallengeDecode => {
                (StatusCode::BAD_REQUEST, ClientError::CODE_CHALLENGE_FORMAT)
            }
            FormatError::CodeChallengeInvalidLength => {
                (StatusCode::BAD_REQUEST, ClientError::CODE_CHALLENGE_FORMAT)
            }
            FormatError::CodeVerifierDecode => {
                (StatusCode::BAD_REQUEST, ClientError::CODE_VERIFIER_FORMAT)
            }
            FormatError::CodeVerifierInvalidLength => {
                (StatusCode::BAD_REQUEST, ClientError::CODE_VERIFIER_FORMAT)
            }
            FormatError::CodeDecode => (StatusCode::BAD_REQUEST, ClientError::CODE_FORMAT),
            FormatError::CodeInvalidLength => (StatusCode::BAD_REQUEST, ClientError::CODE_FORMAT),
            FormatError::StateDecode => (StatusCode::BAD_REQUEST, ClientError::STATE_FORMAT),
            FormatError::StateInvalidLength => (StatusCode::BAD_REQUEST, ClientError::STATE_FORMAT),
            FormatError::NonceDecode => (StatusCode::BAD_REQUEST, ClientError::NONCE_FORMAT),
            FormatError::NonceInvalidLength => (StatusCode::BAD_REQUEST, ClientError::NONCE_FORMAT),
            FormatError::InvalidSecretLength => {
                (StatusCode::BAD_REQUEST, ClientError::COOKIE_SECRET_FORMAT)
            }
            FormatError::InvalidSecret => {
                (StatusCode::BAD_REQUEST, ClientError::COOKIE_SECRET_FORMAT)
            }
            FormatError::MissingAuthSecret => (StatusCode::UNAUTHORIZED, ClientError::NO_AUTH),
            FormatError::InvalidAuthSecret => (StatusCode::UNAUTHORIZED, ClientError::NO_AUTH),
            FormatError::MissingTokenSecret => (StatusCode::UNAUTHORIZED, ClientError::NO_AUTH),
            FormatError::InvalidTokenSecret => (StatusCode::UNAUTHORIZED, ClientError::NO_AUTH),
        }
    }
}

// endregion: --- RegisterError

#[allow(unreachable_patterns)]
impl IntoClientError for Error {
    fn client_status_and_error(&self) -> (StatusCode, crate::log::ClientError) {
        match self {
            Error::NotFound(not_found) => not_found.client_status_and_error(),
            Error::Authorize(authorize) => authorize.client_status_and_error(),
            Error::Confirmation(confirmation) => confirmation.client_status_and_error(),
            Error::Login(login) => login.client_status_and_error(),
            Error::Token(token) => token.client_status_and_error(),
            Error::Matching(matching) => matching.client_status_and_error(),
            Error::Session(session) => session.client_status_and_error(),
            Error::Missing(missing) => missing.client_status_and_error(),
            Error::Security(security) => security.client_status_and_error(),
            Error::Register(register) => register.client_status_and_error(),
            Error::Format(format) => format.client_status_and_error(),

            // Fallback для непредвиденных ошибок
            _ => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),
        }
    }
}
