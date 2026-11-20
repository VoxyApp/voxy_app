//! Main Crate Error

use derive_more::derive::From;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, From)]
pub enum Error {
    // ==================== ДОМЕННЫЕ ====================
    #[from]
    Redis(grapple_db::redis::Error),

    #[from]
    Quic(lib_transport::Error),

    // #[from]
    // Scylla(grapple_db::scylla::Error),
    #[from]
    Token(lib_token::Error),

    #[from]
    Crypto(lib_crypto::Error),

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
// endregion: --- Error Boilerplate
