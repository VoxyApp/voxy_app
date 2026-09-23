//! Main Crate Error.

use derive_more::derive::From;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, From)]
pub enum Error {
    /// Generic internal error — bug, invariant violation, etc.
    Internal(String),

    /// Entity not found in the database (used by repos).
    NotFound(String),

    // ---------------------------------------------------------------
    // Infrastructure
    // ---------------------------------------------------------------
    #[from]
    Env(grapple_utils::envs::Error),

    #[from]
    Sqlx(lib_sqlx::sqlx::Error),

    #[from]
    Io(std::io::Error),

    // ---------------------------------------------------------------
    // Domain
    // ---------------------------------------------------------------
    #[from]
    Auth(lib_auth::Error),

    #[from]
    Token(lib_token::Error),

    #[from]
    Pwd(grapple_pwd::Error),
}

// region:    --- Error Boilerplate

impl core::fmt::Display for Error {
    fn fmt(&self, fmt: &mut core::fmt::Formatter) -> core::result::Result<(), core::fmt::Error> {
        match self {
            Error::Internal(msg) => write!(fmt, "internal error: {msg}"),
            Error::NotFound(what) => write!(fmt, "not found: {what}"),
            Error::Env(e) => write!(fmt, "env error: {e:?}"),
            Error::Sqlx(e) => write!(fmt, "sqlx error: {e}"),
            Error::Io(e) => write!(fmt, "io error: {e}"),
            Error::Auth(e) => write!(fmt, "auth error: {e}"),
            Error::Token(e) => write!(fmt, "token error: {e}"),
            Error::Pwd(e) => write!(fmt, "pwd error: {e:?}"),
        }
    }
}

impl std::error::Error for Error {}

// endregion: --- Error Boilerplate
