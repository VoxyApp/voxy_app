#[cfg(feature = "sqlx")]
pub mod macros {
    pub use lib_sqlx_macro::*;
}

#[cfg(feature = "core")]
pub mod core {
    pub use lib_sqlx_core::*;
}

#[cfg(feature = "core")]
pub use lib_sqlx_core::{AsDb, FromDb, TryFromDb};

#[cfg(feature = "filter")]
pub use lib_sqlx_core::{MAX_PAGE_LIMIT, Page, SqlFilter, SqlOrder};

#[cfg(feature = "sqlx")]
pub use lib_sqlx_macro::{AsDomain, Repo};

#[cfg(feature = "sqlx")]
pub use sqlx;
