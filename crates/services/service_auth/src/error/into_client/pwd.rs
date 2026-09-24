use axum::http::StatusCode;
use grapple_pwd::Error;

use crate::error::{ClientError, IntoClientError};

impl IntoClientError for Error {
    fn client_status_and_error(&self) -> (StatusCode, ClientError) {
        match self {
            Error::PwdWithSchemeFailedParse | Error::Scheme(_) => {
                (StatusCode::UNAUTHORIZED, ClientError::INVALID_PASSWORD)
            }
            Error::DefaultSchemeNotSet
            | Error::FailSpawnBlockForValidate
            | Error::FailSpawnBlockForHash => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ClientError::INTERNAL_SERVER_ERROR,
            ),
        }
    }
}
