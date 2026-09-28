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
//!    именем, что и поле, но возвращающие доменный тип.
//!
//! 5. **Доменная проекция** (опционально) — если указан `#[repo(domain(User))]`,
//!    то `find_*` возвращают `User` вместо `DbUser`, а `find_*_raw` — сырой
//!    `DbUser`. Генерируется `From<DbUser> for User`.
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
//! #[repo(domain(User))]
//! pub struct DbUser {
//!     #[domain]
//!     #[db_type(TenantId)]
//!     pub tenant_id: i64,
//!
//!     #[domain]
//!     #[repo(returning)]
//!     #[db_type(UserId)]
//!     pub id: uuid::Uuid,
//!
//!     #[domain]
//!     pub username: String,
//!
//!     #[repo(audit)]
//!     pub created_at: chrono::DateTime<chrono::Utc>,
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
//! | `#[repo(domain(User))]` | Активирует доменную проекцию: `find_*` возвращают `User`, `find_*_raw` — `DbUser`. |
//!
//! ### На поле
//!
//! | Атрибут                     | `NewX`? | `UpdateX`? | INSERT bind? | SET bind? | RETURNING? | WHERE? | `Domain`? |
//! |-----------------------------|:-------:|:----------:|:------------:|:---------:|:----------:|:------:|:---------:|
//! | PK                          | да      | да         | да           | нет       | нет        | да     | по `#[domain]` |
//! | PK + `returning`            | нет     | да         | нет          | нет       | да         | да     | по `#[domain]` |
//! | обычное                     | да      | да         | да           | да        | нет        | нет    | по `#[domain]` |
//! | `#[repo(returning)]`        | нет     | нет        | нет          | нет       | да         | нет    | по `#[domain]` |
//! | `#[repo(insert_skip)]`      | нет     | да         | нет          | да        | нет        | —      | по `#[domain]` |
//! | `#[repo(update_skip)]`      | да      | нет        | да           | нет       | нет        | —      | по `#[domain]` |
//! | `#[repo(audit)]`            | нет     | нет        | нет          | нет       | нет        | —      | по `#[domain]` |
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
//! | `#[domain]`            | Поле попадает в доменную проекцию. Только вместе с `#[repo(domain(...))]`. |
//! | `#[domain(convert = "fn")]` | Пост-обработка **поверх** `db_type`. Полезно для кастомной логики поверх `FromDb`. |
//! | `#[domain(rename = "name")]` | Переименование поля в доменной проекции. |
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
//! при `UPDATE`. Пример — `deleted_at` / `deleted_by`.
//!
//! ### Про `#[repo(update_skip)]` в одиночку
//!
//! Поле пишется при `INSERT`, но **никогда не меняется** при `UPDATE`.
//! Пример — `created_by`.
//!
//! ### Про `#[domain]`
//!
//! **Только поля с `#[domain]` попадают в доменную структуру.**
//!
//! - `#[domain]` без `#[repo(domain(...))]` — ошибка компиляции.
//! - `#[repo(domain(...))]` без хотя бы одного `#[domain]` — ошибка компиляции.
//! - `convert` применяется **после** `db_type`:
//!   `db.field → db_type (FromDb/TryFromDb) → convert`.
//!
//! ### Запрещённые комбинации
//!
//! - `returning` + `insert_skip`.
//! - `returning` + `update_skip`.
//! - `insert_skip` на PK.
//! - `returning`/`insert_skip`/`update_skip` на `partial`-структуре.
//!
//! ## Про `partial`
//!
//! `partial` означает «проекция не содержит всех полей, нужных для `INSERT`».
//! Через неё нельзя делать `insert`, но можно `update`.
//!
//! ## Требования к доменным типам
//!
//! Для каждого типа `T` в `#[db_type(T)]` должны существовать:
//!
//! - `impl AsDb<U> for T` — `T` → DB-представление `U`.
//! - `impl FromDb<U> for T` — DB-представление `U` → `T`.
//! - `impl TryFromDb<U> for T` (если `safe`) — как `FromDb`, но с ошибкой.
//!
//! ## Compile-time SQL
//!
//! Все методы идут через `sqlx::query_as!` / `sqlx::query_scalar!` /
//! `sqlx::query!`, поэтому SQL проверяется на этапе компиляции.

use proc_macro::TokenStream;
use syn::{parse_macro_input, DeriveInput};

mod attrs;
mod fields;
mod generate;

/// Derive SQL constants + CRUD methods + `NewX`/`UpdateX` + optional domain.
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
        no_accessor,
        domain
    )
)]
pub fn derive_repo(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match generate::expand(input) {
        Ok(ts) => ts.into(),
        Err(e) => e.to_compile_error().into(),
    }
}
