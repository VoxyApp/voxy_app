use serde::Serialize;

#[allow(unused)]
pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, Serialize)]
#[allow(unused)]
pub enum Error {
    CtxCannotNewRootCtx,
    CtxTempHaveSessionId,
    CtxNoSessionId,
    CtxMissingField(&'static str),
    CtxNoClientId,
    CtxNoAttributes,
}

// region:    --- Error Boilerplate
impl core::fmt::Display for Error {
    fn fmt(&self, fmt: &mut core::fmt::Formatter) -> core::result::Result<(), core::fmt::Error> {
        write!(fmt, "{self:?}")
    }
}

impl std::error::Error for Error {}
// endregion: --- Error Boilerplate
