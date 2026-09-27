//! # lib_repo_macro
//!
//! Proc-macro for boilerplate-free SQL repositories built on `sqlx`.
//!
//! ## What it does
//!
//! For a struct with `#[derive(Repo)]` the macro generates:
//!
//! 1. **`pub const SQL_*`** — string constants for every CRUD operation.
//!    Useful for logging, debugging, and external `sqlx::query_as(...)` calls.
//!
//! 2. **CRUD methods** (`find_by_pk`, `find_all`, `insert`, `update`,
//!    `delete_by_pk`, `exists_by_pk`, `find_all_in_scope`, `count_in_scope`,
//!    `find_by_<field>` for `#[unique]` / `find_all_by_<field>` for `#[index]`).
//!    Все методы принимают **доменные типы** для полей с `#[db_type(...)]`
//!    (например `TenantId`, `UserId`), а не «сырые» `i64` / `uuid::Uuid`.
//!
//! 3. **Акцессоры** для каждого поля с `#[db_type(...)]` — методы с тем же
//!    именем, что и поле, но возвращающие доменный тип:
//!
//!    ```ignore
//!    session.tenant_id   // i64        (поле)
//!    session.tenant_id() // TenantId   (сгенерированный акцессор)
//!    ```
//!
//! ## Example
//!
//! ```ignore
//! use lib_sqlx::Repo;
//! use lib_protocol::identifiers::{TenantId, UserId};
//!
//! #[derive(Debug, Clone, sqlx::FromRow, Repo)]
//! #[table("users")]
//! #[pk(tenant_id, id)]
//! pub struct DbUser {
//!     #[db_type(TenantId)]
//!     pub tenant_id: i64,
//!
//!     #[db_type(UserId)]
//!     #[repo(returning)]
//!     pub id: uuid::Uuid,
//!
//!     pub username: String,
//!
//!     #[sqlx_type("[u8; 16]")]
//!     pub perms: [u8; 16],
//!
//!     pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
//! }
//! ```
//!
//! Generated (сокращённо):
//!
//! ```ignore
//! impl DbUser {
//!     pub const SQL_SELECT: &'static str = "...";
//!     pub const SQL_SELECT_BY_PK: &'static str = "...";
//!     pub const SQL_INSERT: &'static str = "...";
//!     pub const SQL_UPDATE: &'static str = "...";
//!     pub const SQL_DELETE_BY_PK: &'static str = "...";
//!     pub const SQL_EXISTS_BY_PK: &'static str = "...";
//!     pub const SQL_SELECT_IN_SCOPE: &'static str = "...";
//!     pub const SQL_COUNT_IN_SCOPE: &'static str = "...";
//!
//!     // CRUD — параметры доменные, благодаря #[db_type(...)]
//!     pub async fn find_by_pk(
//!         pool: &sqlx::PgPool,
//!         tenant_id: TenantId,
//!         id: UserId,
//!     ) -> sqlx::Result<Option<Self>>;
//!
//!     pub async fn find_all(pool: &sqlx::PgPool)
//!         -> sqlx::Result<Vec<Self>>;
//!
//!     pub async fn find_all_in_scope(
//!         pool: &sqlx::PgPool,
//!         tenant_id: TenantId,
//!     ) -> sqlx::Result<Vec<Self>>;
//!
//!     pub async fn count_in_scope(
//!         pool: &sqlx::PgPool,
//!         tenant_id: TenantId,
//!     ) -> sqlx::Result<i64>;
//!
//!     pub async fn insert(pool: &sqlx::PgPool, item: Self)
//!         -> sqlx::Result<UserId>;                 // т.к. id — #[repo(returning)]
//!
//!     pub async fn update(pool: &sqlx::PgPool, item: &Self)
//!         -> sqlx::Result<bool>;
//!
//!     pub async fn delete_by_pk(
//!         pool: &sqlx::PgPool,
//!         tenant_id: TenantId,
//!         id: UserId,
//!     ) -> sqlx::Result<bool>;
//!
//!     pub async fn exists_by_pk(
//!         pool: &sqlx::PgPool,
//!         tenant_id: TenantId,
//!         id: UserId,
//!     ) -> sqlx::Result<bool>;
//!
//!     // Акцессоры из #[db_type(...)]
//!     #[inline] pub fn tenant_id(&self) -> TenantId { ... }
//!     #[inline] pub fn id(&self)        -> UserId   { ... }
//! }
//! ```
//!
//! ## Attributes
//!
//! ### На структуре
//!
//! | Атрибут                          | Значение                                            |
//! |----------------------------------|-----------------------------------------------------|
//! | `#[table("...")]`                | имя таблицы (обязательно)                           |
//! | `#[pk(field, ...)]`              | компоненты PK в порядке следования (обязательно)    |
//! | `#[repo(partial)]`               | не генерировать `insert` (только чтение/update)     |
//!
//! ### На поле
//!
//! | Атрибут                          | Значение                                                    |
//! |----------------------------------|-------------------------------------------------------------|
//! | `#[sqlx_type("...")]`            | override типа колонки для `query_as!`                       |
//! | `#[db_type(Path)]`               | доменный тип; включает `AsDb`/`FromDb` + акцессор           |
//! | `#[no_accessor]`                 | не генерировать акцессор для `#[db_type]`-поля              |
//! | `#[repo(returning)]`             | это `RETURNING`-поле (только одно или несколько в `insert`) |
//! | `#[unique]`                      | генерировать `find_by_<field>`                              |
//! | `#[index]`                       | генерировать `find_all_by_<field>`                          |
//!
//! ### Пример с `#[no_accessor]`
//!
//! Если для поля уже есть ручной акцессор:
//!
//! ```ignore
//! #[db_type(PermMask)]
//! #[no_accessor]
//! #[sqlx_type("[u8; 16]")]
//! pub perms: [u8; 16],
//! ```
//!
//! ## Требования к доменным типам
//!
//! Для каждого типа `T` в `#[db_type(T)]` должны существовать:
//!
//! - `impl AsDb<U> for T`  — `T` → DB-представление `U`;
//! - `impl FromDb<U> for T` — DB-представление `U` → `T`.
//!
//! Для `Option`-полей есть blanket-impl'ы в `lib_sqlx_core`:
//!
//! ```ignore
//! impl<T, U> AsDb<Option<U>>  for Option<T> where T: AsDb<U>   { ... }
//! impl<T, U> FromDb<Option<U>> for Option<T> where T: FromDb<U> { ... }
//! ```
//!
//! ## Compile-time SQL
//!
//! Все методы идут через `sqlx::query_as!` / `sqlx::query_scalar!` /
//! `sqlx::query!`, поэтому SQL проверяется на этапе компиляции. Для этого
//! нужен либо `DATABASE_URL` в окружении, либо подготовленный `.sqlx/`
//! (см. `cargo sqlx prepare`).

use proc_macro::TokenStream;
use syn::{parse_macro_input, DeriveInput};

mod attrs;
mod domain;
mod fields;
mod generate;

/// Derive SQL constants + CRUD methods for a struct.
///
/// See crate docs for details.
#[proc_macro_derive(
    Repo,
    attributes(table, sqlx_type, repo, pk, unique, index, db_type, safe, no_accessor)
)]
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
