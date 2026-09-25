use axum::{
    body::Body,
    extract::FromRequestParts,
    http::{Request, request::Parts},
    middleware::Next,
    response::Response,
};
use grapple_utils::time::now_utc;
use lib_protocol::identifiers::{IdUuid, RequestId};
use tower_cookies::cookie::time::OffsetDateTime;
use tracing::debug;

use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct ReqStamp {
    pub uuid: RequestId,
    pub time_in: OffsetDateTime,
}

pub async fn mw_req_stamp_resolver(mut req: Request<Body>, next: Next) -> Response {
    debug!("{:<12} - mw_req_stamp_resolver", "MIDDLEWARE");

    let time_in = now_utc();
    let uuid = RequestId::new_v4();

    req.extensions_mut().insert(ReqStamp { uuid, time_in });

    next.run(req).await
}

impl<S: Send + Sync> FromRequestParts<S> for ReqStamp {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self> {
        parts
            .extensions
            .get::<ReqStamp>()
            .cloned()
            .ok_or(Error::ReqStampNotInReqExt)
    }
}
