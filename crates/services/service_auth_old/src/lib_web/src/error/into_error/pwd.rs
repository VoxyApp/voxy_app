use crate::{error::IntoClientError, log::ClientError};
use axum::http::StatusCode;
use grapple_pwd::Error;

impl IntoClientError for Error {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            // Все проблемы с паролем = 401
            Error::PwdWithSchemeFailedParse | Error::Scheme(_) => {
                (StatusCode::UNAUTHORIZED, ClientError::INVALID_PASSWORD)
            }

            // Серверные ошибки = 500
            Error::DefaultSchemeNotSet
            | Error::FailSpawnBlockForValidate
            | Error::FailSpawnBlockForHash => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),
        }
    }
}
