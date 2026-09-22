//! Main Crate Error

use derive_more::derive::From;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, From)]
pub enum Error {
    CommonPasswordsInitError,
    CommonPasswordsFileNotExists,
    CommonPasswordsFileEmpty,

    // -- Externals
    #[from]
    Core(lib_web::core::Error),
    #[from]
    Pwd(grapple_pwd::Error),
    #[from]
    Redis(lib_web::core::db::redis::Error),
    #[from]
    Scylla(lib_web::core::db::scylla::Error),
    #[from]
    TokenConfig(lib_web::auth::token::Error),
    #[from]
    Charybdis(lib_web::core::db::scylla::charybdis::errors::CharybdisError),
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
