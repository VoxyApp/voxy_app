use axum::http::StatusCode;

use crate::error::{ClientError, Error, IntoClientError, OAuth2Error};

impl IntoClientError for Error {
    #[allow(unreachable_patterns)]
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            // Контекст
            Error::CtxError(e) => e.client_status_and_error(),

            // Доменные
            Error::Auth(e) => e.client_status_and_error(),
            Error::Token(e) => e.client_status_and_error(),
            Error::Pwd(e) => e.client_status_and_error(),

            // OAuth2 spec — на случай, если mw_response_map не перехватит
            Error::OAuth2(e) => oauth2_to_client(*e),

            // Валидация
            Error::Validation(e) => (
                StatusCode::BAD_REQUEST,
                ClientError::VALIDATION_FAIL {
                    errors: e.to_owned(),
                },
            ),

            // БД / Redis
            Error::Sqlx(_) | Error::Redis(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::SERVICE_ERROR,
            ),

            // Внутренние
            Error::Internal(_)
            | Error::RenderError
            | Error::TimeFormatError
            | Error::ReqStampNotInReqExt
            | Error::EncryptFailed
            | Error::DecryptFailed
            | Error::Serialization(_)
            | Error::Crypto(_)
            | Error::Io(_)
            | Error::Deserialization(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),
        }
    }
}

fn oauth2_to_client(e: OAuth2Error) -> (StatusCode, ClientError) {
    match e {
        OAuth2Error::InvalidRequest { .. } => (
            StatusCode::BAD_REQUEST,
            ClientError::VALIDATION_FAIL {
                errors: validator::ValidationErrors::new(),
            },
        ),
        OAuth2Error::InvalidClient => (StatusCode::UNAUTHORIZED, ClientError::CLIENT_NOT_FOUND),
        OAuth2Error::InvalidGrant => (StatusCode::UNAUTHORIZED, ClientError::INVALID_CODE),
        OAuth2Error::UnauthorizedClient => (StatusCode::FORBIDDEN, ClientError::CLIENT_NOT_PRIVATE),
        OAuth2Error::UnsupportedGrantType => (
            StatusCode::BAD_REQUEST,
            ClientError::VALIDATION_FAIL {
                errors: validator::ValidationErrors::new(),
            },
        ),
        OAuth2Error::InvalidScope => (StatusCode::BAD_REQUEST, ClientError::NO_PERMISSIONS),
    }
}
