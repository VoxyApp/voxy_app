// lib_core/src/model_manager/mod.rs
use derive_more::derive::From;

pub mod caching;
pub mod ctx;
pub mod db;
pub mod mm;

// Error тип
#[derive(Debug, From)]
pub enum Error {
    #[from]
    Redis(grapple_db::redis::Error),

    #[from]
    Scylla(grapple_db::scylla::Error),

    // Добавьте другие ошибки по мере необходимости
    #[from]
    Config(String),
}

impl core::fmt::Display for Error {
    fn fmt(&self, fmt: &mut core::fmt::Formatter) -> core::result::Result<(), core::fmt::Error> {
        write!(fmt, "{self:?}")
    }
}

impl std::error::Error for Error {}

pub type Result<T> = core::result::Result<T, Error>;
