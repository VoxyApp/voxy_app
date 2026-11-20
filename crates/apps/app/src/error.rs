//! Main Crate Error

use derive_more::derive::From;
use lib_media::{vibraudio, vibravidio};

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, From)]
pub enum Error {
    // ==================== ДОМЕННЫЕ ====================
    #[from]
    Transport(lib_transport::Error),

    #[from]
    Bus(lib_media::bus::Error),

    #[from]
    Vibraudio(vibraudio::core::Error),

    #[from]
    Vibravidio(vibravidio::core::Error),

    #[from]
    Media(lib_media::Error),

    #[from]
    Eframe(eframe::Error),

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
