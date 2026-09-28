//! # lib_sqlx_macro
//!
//! Proc-macro для генерации SQL-репозиториев на `sqlx` без бойлерплейта.
//!
//! ## Что генерирует `#[derive(Repo)]`
//!
//! Для структуры с `#[derive(Repo)]` макрос генерирует:
//!
//! 1. **`pub const SQL_*`** — строковые константы для каждой CRUD-операции.
//!    Полезны для логирования, отладки, внешних вызовов `sqlx::query_as(...)`.
//!
//! 2. **Проекции для записи** — `NewXxx` и `UpdateXxx`:
//!    - `NewXxx` — поля, реально участвующие в `INSERT`.
//!    - `UpdateXxx` — PK + изменяемые поля, участвующие в `UPDATE`.
//!    Обе содержат **доменные типы** для `#[db_type]`-полей.
//!
//! 3. **CRUD-методы** (`find_by_pk`, `find_all`, `insert`, `update`,
//!    `delete_by_pk`, `exists_by_pk`, `find_all_in_scope`, `count_in_scope`,
//!    `find_by_<field>` для `#[unique]`, `find_all_by_<field>` для `#[index]`).
//!
//!    - `insert(pool, NewXxx)` — принимает проекцию вставки.
//!    - `update(pool, UpdateXxx)` — принимает проекцию обновления.
//!    - Остальные методы принимают доменные типы.
//!
//! 4. **Акцессоры** для каждого поля с `#[db_type(...)]` — методы с тем же
//!    именем, что и поле, но возвращающие доменный тип:
//!
//!    ```ignore
//!    session.tenant_id   // i64        (поле)
//!    session.tenant_id() // TenantId   (сгенерированный акцессор)
//!    ```
//!
//! ## Пример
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
//!     #[repo(returning)]
//!     #[db_type(UserId)]
//!     pub id: uuid::Uuid,
//!
//!     pub username: String,
//!
//!     #[sqlx_type("[u8; 16]")]
//!     pub perms: [u8; 16],
//!
//!     #[repo(audit)]
//!     pub created_at: chrono::DateTime<chrono::Utc>,
//!
//!     #[repo(insert_skip)]
//!     pub deleted_at: Option<chrono::DateTime<chrono::Utc>>,
//! }
//! ```
//!
//! Сгенерировано (сокращённо):
//!
//! ```ignore
//! // Проекция вставки — без returning/insert_skip/audit
//! #[derive(Debug, Clone)]
//! pub struct NewUser {
//!     pub tenant_id: TenantId,
//!     pub username: String,
//!     pub perms: [u8; 16],
//! }
//!
//! // Проекция обновления — PK + изменяемые поля
//! #[derive(Debug, Clone)]
//! pub struct UpdateUser {
//!     pub tenant_id: TenantId,   // PK
//!     pub id: UserId,            // PK + returning, но нужен для WHERE
//!     pub username: String,
//!     pub perms: [u8; 16],
//!     pub deleted_at: Option<chrono::DateTime<chrono::Utc>>,
//! }
//!
//! impl DbUser {
//!     pub const SQL_SELECT: &'static str = "...";
//!     pub const SQL_SELECT_BY_PK: &'static str = "...";
//!     pub const SQL_INSERT: &'static str = "...";
//!     pub const SQL_UPDATE: &'static str = "...";
//!     // ...
//!
//!     pub async fn find_by_pk(
//!         pool: &sqlx::PgPool,
//!         tenant_id: TenantId,
//!         id: UserId,
//!     ) -> sqlx::Result<Option<Self>>;
//!
//!     pub async fn insert(
//!         pool: &sqlx::PgPool,
//!         item: NewUser,
//!     ) -> sqlx::Result<UserId>;
//!
//!     pub async fn update(
//!         pool: &sqlx::PgPool,
//!         item: UpdateUser,
//!     ) -> sqlx::Result<bool>;
//!
//!     #[inline] pub fn tenant_id(&self) -> TenantId { ... }
//!     #[inline] pub fn id(&self) -> UserId { ... }
//! }
//! ```
//!
//! ## Атрибуты
//!
//! ### На структуре
//!
//! | Атрибут                | Значение                                                     |
//! |------------------------|--------------------------------------------------------------|
//! | `#[table("...")]`      | Имя таблицы (обязательно).                                   |
//! | `#[pk(field, ...)]`    | Компоненты PK в порядке следования (обязательно).            |
//! | `#[repo(partial)]`     | Не генерировать `NewXxx`/`insert` (проекция без полного набора NOT NULL). |
//!
//! ### На поле
//!
//! | Атрибут                     | `NewX`? | `UpdateX`? | INSERT bind? | SET bind? | RETURNING? | WHERE? |
//! |-----------------------------|:-------:|:----------:|:------------:|:---------:|:----------:|:------:|
//! | PK                          | да      | да         | да           | нет       | нет        | да     |
//! | PK + `returning`            | нет     | да         | нет          | нет       | да         | да     |
//! | обычное                     | да      | да         | да           | да        | нет        | нет    |
//! | `#[repo(returning)]`        | нет     | нет        | нет          | нет       | да         | нет    |
//! | `#[repo(insert_skip)]`      | нет     | да         | нет          | да        | нет        | —      |
//! | `#[repo(update_skip)]`      | да      | нет        | да           | нет       | нет        | —      |
//! | `#[repo(audit)]`            | нет     | нет        | нет          | нет       | нет        | —      |
//!
//! Плюс:
//!
//! | Атрибут                | Значение                                                      |
//! |------------------------|---------------------------------------------------------------|
//! | `#[sqlx_type("...")]`  | Override типа колонки для `query_as!` (например `"[u8; 16]"`).|
//! | `#[db_type(Path)]`     | Доменный тип; включает `AsDb`/`FromDb` + акцессор.            |
//! | `#[db_type(Path, safe)]` | Как `db_type`, но через `TryFromDb` с `unwrap_or_default()`.|
//! | `#[no_accessor]`       | Не генерировать акцессор для `#[db_type]`-поля.               |
//! | `#[unique]`            | Генерировать `find_by_<field>`.                                |
//! | `#[index]`             | Генерировать `find_all_by_<field>`.                            |
//!
//! ### Про `#[repo(audit)]`
//!
//! Шорткат для `insert_skip + update_skip`: поле не пишется ни при `INSERT`,
//! ни при `UPDATE`. Применяется к audit-полям, которые полностью управляются
//! триггерами БД (`created_at`, `updated_at`).
//!
//! ### Про `#[repo(insert_skip)]` в одиночку
//!
//! Поле не пишется при `INSERT` (DEFAULT в миграции), но **может** писаться
//! при `UPDATE`. Пример — `deleted_at` / `deleted_by`: заполняются при
//! soft-delete.
//!
//! ### Про `#[repo(update_skip)]` в одиночку
//!
//! Поле пишется при `INSERT`, но **никогда не меняется** при `UPDATE`.
//! Пример — `created_by`.
//!
//! ### Запрещённые комбинации
//!
//! - `returning` + `insert_skip` — поле не может одновременно возвращаться
//!   из `RETURNING` и заполняться через `DEFAULT` без возврата.
//! - `returning` + `update_skip` — `returning`-поля никогда не апдейтятся.
//! - `insert_skip` на PK — PK либо явный, либо `returning`.
//! - `returning`/`insert_skip`/`update_skip` на `partial`-структуре.
//!
//! ## Про `partial`
//!
//! `partial` означает «проекция не содержит всех полей, нужных для `INSERT`».
//! Через неё нельзя делать `insert`, потому что SQL был бы невалиден
//! (часть `NOT NULL`-колонок без `DEFAULT` осталась бы незаполненной).
//!
//! При этом `update` через `partial` **разрешён** — это осмысленный способ
//! точечно менять поля. Пример: `DbUserPassword` (смена пароля),
//! `DbSessionRevoke` (отзыв сессии).
//!
//! ## Требования к доменным типам
//!
//! Для каждого типа `T` в `#[db_type(T)]` должны существовать:
//!
//! - `impl AsDb<U> for T` — `T` → DB-представление `U`.
//! - `impl FromDb<U> for T` — DB-представление `U` → `T`.
//! - `impl TryFromDb<U> for T` (если `safe`) — как `FromDb`, но с ошибкой.
//!
//! Для `Option`-полей есть blanket-impl'ы в `lib_sqlx_core`:
//!
//! ```ignore
//! impl<T, U> AsDb<Option<U>> for Option<T> where T: AsDb<U> { ... }
//! impl<T, U> FromDb<Option<U>> for Option<T> where T: FromDb<U> { ... }
//! ```
//!
//! ## Compile-time SQL
//!
//! Все методы идут через `sqlx::query_as!` / `sqlx::query_scalar!` /
//! `sqlx::query!`, поэтому SQL проверяется на этапе компиляции. Нужен либо
//! `DATABASE_URL` в окружении, либо подготовленный `.sqlx/` (см. `cargo sqlx prepare`).

use proc_macro::TokenStream;
use syn::{parse_macro_input, DeriveInput};

mod attrs;
mod domain;
mod fields;
mod generate;

/// Derive SQL constants + CRUD methods + `NewX`/`UpdateX` projections.
///
/// См. документацию crate для деталей.
#[proc_macro_derive(
    Repo,
    attributes(
        table,
        sqlx_type,
        repo,
        pk,
        unique,
        index,
        db_type,
        safe,
        no_accessor
    )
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
/// #[derive(AsDomain)]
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
