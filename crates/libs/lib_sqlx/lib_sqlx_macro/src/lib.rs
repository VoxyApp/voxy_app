//! # lib_repo_macro
//!
//! Proc-macro for boilerplate-free SQL repositories built on `sqlx`.
//!
//! ## What it does
//!
//! For a struct with `#[derive(Repo)]`:
//!
//! 1. Generates **`pub const SQL_*`** string constants for every CRUD operation.
//!    Useful for logging, debugging, and external `sqlx::query_as(...)` calls.
//!
//! 2. Generates **CRUD methods** (`find_by_id`, `find_all`, `insert`, `update`,
//!    `delete_by_id`, `exists_by_id`, `count`) that use the **same SQL** via
//!    `sqlx::query_as!` — so compile-time SQL verification is preserved.
//!
//! ## Example
//!
//! ```ignore
//! use lib_repo_macro::Repo;
//!
//! #[derive(Debug, Clone, sqlx::FromRow, Repo)]
//! #[table("users")]
//! pub struct DbUser {
//!     pub id: uuid::Uuid,
//!     pub tenant_id: i32,
//!     pub username: String,
//!
//!     #[sqlx_type("[u8; 16]")]
//!     pub perms: [u8; 16],
//!
//!     pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
//! }
//! ```
//!
//! Generated:
//!
//! ```ignore
//! impl DbUser {
//!     pub const SQL_SELECT: &'static str = "...";
//!     pub const SQL_SELECT_BY_ID: &'static str = "...";
//!     pub const SQL_INSERT: &'static str = "...";
//!     pub const SQL_UPDATE: &'static str = "...";
//!     pub const SQL_DELETE_BY_ID: &'static str = "...";
//!     pub const SQL_EXISTS_BY_ID: &'static str = "...";
//!     pub const SQL_COUNT: &'static str = "...";
//!
//!     pub async fn find_by_id(pool: &sqlx::PgPool, id: uuid::Uuid)
//!         -> sqlx::Result<Option<Self>>;
//!     pub async fn find_all(pool: &sqlx::PgPool)
//!         -> sqlx::Result<Vec<Self>>;
//!     pub async fn insert(pool: &sqlx::PgPool, item: &Self)
//!         -> sqlx::Result<()>;
//!     pub async fn update(pool: &sqlx::PgPool, item: &Self)
//!         -> sqlx::Result<bool>;
//!     pub async fn delete_by_id(pool: &sqlx::PgPool, id: uuid::Uuid)
//!         -> sqlx::Result<bool>;
//!     pub async fn exists_by_id(pool: &sqlx::PgPool, id: uuid::Uuid)
//!         -> sqlx::Result<bool>;
//!     pub async fn count(pool: &sqlx::PgPool) -> sqlx::Result<i64>;
//! }
//! ```

use proc_macro::TokenStream;
use syn::{parse_macro_input, DeriveInput};

mod attrs;
mod domain;
mod fields;
mod generate;

/// Derive SQL constants + CRUD methods for a struct.
///
/// See crate docs for details.
#[proc_macro_derive(Repo, attributes(table, sqlx_type, repo, pk, unique, index))]
pub fn derive_repo(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match generate::expand(input) {
        Ok(ts) => ts.into(),
        Err(e) => e.to_compile_error().into(),
    }
}

/// Derive `From<Db> for Domain` + `as_domain` / `into_domain`.
///
/// ```ignore
/// #[derive(DbToDomain)]
/// #[domain(User)]
/// pub struct DbUser {
///     #[domain(convert = "UserId::from_uuid")]
///     pub id: uuid::Uuid,
///
///     #[domain]
///     pub username: String,
///
///     pub pwd_hash: Option<String>,  // НЕ попадёт в User
/// }
/// ```
#[proc_macro_derive(AsDomain, attributes(domain))]
pub fn derive_db_to_domain(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match domain::expand(input) {
        Ok(ts) => ts.into(),
        Err(e) => e.to_compile_error().into(),
    }
}
