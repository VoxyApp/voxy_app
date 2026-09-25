use crate::{Error, Result, ctx::Ctx, error::ClientError, web::middleware::ReqStamp};
use axum::http::{Method, Uri};
use grapple_utils::time::{format_time, now_utc};
use lib_protocol::identifiers::{RequestId, UserId};
use serde::Serialize;
use serde_json::{Value, json};
use serde_with::skip_serializing_none;
use tower_cookies::cookie::time::Duration;
use tracing::{debug, error};

// =============================================================
// Внутренняя ошибка → NATS (пока console)
// =============================================================

pub fn publish_internal_error(payload: InternalErrorPayload) {
    error!(
        target: "internal_errors",
        event = "NATS_PUBLISH",
        payload = %serde_json::to_string(&payload)
            .unwrap_or_else(|_| "<serialize failed>".into()),
        "internal error published"
    );
}

#[skip_serializing_none]
#[derive(Serialize)]
pub struct InternalErrorPayload {
    pub req_uuid: RequestId,
    pub http_method: String,
    pub http_path: String,
    /// `Error::as_ref()` → "Auth", "Token", "Sqlx", ...
    pub error_type: String,
    /// Полный `Debug`-вывод — вся цепочка `#[from]`.
    pub error_debug: String,
    pub user_id: Option<UserId>,
    pub timestamp: String,
}

impl InternalErrorPayload {
    pub fn from_request(
        req_uuid: RequestId,
        http_method: &Method,
        uri: &Uri,
        ctx: Option<Ctx>,
        error: &Error,
    ) -> Self {
        Self {
            req_uuid,
            http_method: http_method.to_string(),
            http_path: uri.to_string(),
            error_type: error.as_ref().to_string(),
            error_debug: format!("{error:?}"),
            user_id: ctx.and_then(|c| c.user_id()),
            timestamp: format_time(now_utc()).unwrap_or_else(|_| "<time err>".into()),
        }
    }
}

// =============================================================
// Публичный log_request
// =============================================================

pub async fn log_request(
    http_method: Method,
    uri: Uri,
    req_stamp: ReqStamp,
    ctx: Option<Ctx>,
    web_error: Option<&Error>,
    client_error: Option<ClientError>,
) -> Result<()> {
    // -- Prep error: НЕ сериализуем Error, только тип + Debug.
    let error_type = web_error.map(|se| se.as_ref().to_string());
    let error_debug = web_error.map(|se| format!("{se:?}"));

    // -- Prep Req Information
    let ReqStamp { uuid, time_in } = req_stamp;
    let now = now_utc();
    let duration: Duration = now - time_in;
    let duration_ms = (duration.as_seconds_f64() * 1_000_000.).floor() / 1_000.;

    let log_line = RequestLogLine {
        uuid,
        timestamp: format_time(now).map_err(|_| Error::TimeFormatError)?,
        time_in: format_time(time_in).map_err(|_| Error::TimeFormatError)?,
        duration_ms,

        http_path: uri.to_string(),
        http_method: http_method.to_string(),

        user_id: ctx.map(|c| c.user_id()).unwrap_or_default(),

        client_error_type: client_error.map(|e| e.as_ref().to_string()),

        error_type,
        error_debug,
    };

    debug!("REQUEST LOG LINE:\n{}", json!(log_line));

    // -- Внутренняя ошибка → NATS (пока console)
    if let Some(err) = web_error {
        let payload = InternalErrorPayload::from_request(uuid, &http_method, &uri, ctx, err);
        publish_internal_error(payload);
    }

    Ok(())
}

#[skip_serializing_none]
#[derive(Serialize)]
struct RequestLogLine {
    uuid: RequestId,
    timestamp: String,
    time_in: String,
    duration_ms: f64,

    user_id: Option<UserId>,

    http_path: String,
    http_method: String,

    client_error_type: Option<String>,
    error_type: Option<String>,
    error_debug: Option<String>,
}
