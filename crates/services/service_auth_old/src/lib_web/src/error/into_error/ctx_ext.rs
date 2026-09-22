use crate::{error::IntoClientError, log::ClientError, middleware::mw_auth::CtxExtError};
use axum::http::StatusCode;

impl IntoClientError for CtxExtError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            // 🔐 Authorization - 403 Forbidden
            CtxExtError::InsufficientPermissions => {
                (StatusCode::FORBIDDEN, ClientError::INSUFFICIENT_PERMISSIONS)
            }

            // 🔑 Authentication - 401 Unauthorized
            CtxExtError::TokenNotFound
            | CtxExtError::TokenValidationFailed
            | CtxExtError::SubInvalidFormat
            | CtxExtError::ClientIdInvalidFormat
            | CtxExtError::UserIdInvalidFormat
            | CtxExtError::SessionIdInvalidFormat
            | CtxExtError::TempTokenHasSessionId
            | CtxExtError::FailValidate
            | CtxExtError::SessionIdRequired
            | CtxExtError::CtxNotInRequestExt => {
                (StatusCode::UNAUTHORIZED, ClientError::TOKEN_MALFORMED)
            }

            // 👤 User related - 401 Unauthorized
            CtxExtError::UserNotFound => (StatusCode::UNAUTHORIZED, ClientError::USER_NOT_FOUND),

            // 💥 Internal Server Errors - 500
            CtxExtError::CtxCreateFail(_)
            | CtxExtError::CannotSetTokenCookie
            | CtxExtError::AllowedClientsNotInitialized
            | CtxExtError::LoadAllowedClientsFailed => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),

            // Fallback
            #[allow(unreachable_patterns)]
            _ => (StatusCode::UNAUTHORIZED, ClientError::NO_AUTH),
        }
    }
}
