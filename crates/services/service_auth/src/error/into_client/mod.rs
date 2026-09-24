mod auth;
mod ctx;
mod pwd;
mod token;
mod top;

use super::ClientError;
use axum::http::StatusCode;

pub trait IntoClientError {
    fn client_status_and_error(&self) -> (StatusCode, ClientError);
}
