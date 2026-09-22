//! Main Crate Error

use derive_more::derive::From;

use crate::config;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, From)]
pub enum Error {
    Internal(String),
    NotFound(String),

    #[from]
    Env(grapple_utils::envs::Error),

    #[from]
    Sqlx(sqlx::Error),

    #[from]
    Io(std::io::Error),
}

// region:    --- Error Boilerplate

impl core::fmt::Display for Error {
    fn fmt(&self, fmt: &mut core::fmt::Formatter) -> core::result::Result<(), core::fmt::Error> {
        write!(fmt, "{self:?}")
    }
}

impl std::error::Error for Error {}

// endregion: --- Error Boilerplate
