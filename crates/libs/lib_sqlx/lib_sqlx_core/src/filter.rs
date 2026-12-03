//! Filtering / ordering / pagination primitives for `Repo::find_filtered`.
//!
//! Всё, что тут есть, — runtime. Compile-time SQL достигается только в
//! статических методах `Repo` (`find_by_pk`, `find_all`, ...). Для
//! динамических запросов используется `sqlx::QueryBuilder`.

use sqlx::{Database, QueryBuilder};

#[cfg(feature = "postgres")]
type DefaultDatabase = sqlx::Postgres;
#[cfg(all(not(feature = "postgres"), feature = "sqlite"))]
type DefaultDatabase = sqlx::Sqlite;
#[cfg(not(any(feature = "postgres", feature = "sqlite")))]
compile_error!("filter requires the postgres or sqlite feature");

/// Предел для `Page::limit`, чтобы никто случайно не сделал `SELECT *`.
pub const MAX_PAGE_LIMIT: i64 = 1_000;

/// Limit/Offset пагинация.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    limit: i64,
    offset: i64,
}

impl Page {
    pub fn new(limit: i64, offset: i64) -> Self {
        Self {
            limit: limit.clamp(1, MAX_PAGE_LIMIT),
            offset: offset.max(0),
        }
    }

    pub fn first(limit: i64) -> Self {
        Self::new(limit, 0)
    }

    pub const fn limit(&self) -> i64 {
        self.limit
    }

    pub const fn offset(&self) -> i64 {
        self.offset
    }
}

impl Default for Page {
    fn default() -> Self {
        Self::first(50)
    }
}

/// Дописать `AND ...` в `WHERE`.
///
/// Реализации **обязаны**:
///
/// - использовать `push_bind` для значений (не `push`), иначе — SQL-инъекция;
/// - использовать `push` только для идентификаторов и операторов, известных
///   на этапе компиляции;
/// - **не** добавлять `tenant_id` — `find_filtered` уже добавил его первым
///   по гарантии.
pub trait SqlFilter<DB: Database = DefaultDatabase> {
    fn apply(&self, qb: &mut QueryBuilder<DB>);
}

/// Дописать список колонок для `ORDER BY`, БЕЗ самого `ORDER BY`.
///
/// Реализации **обязаны**:
///
/// - использовать только идентификаторы (не bind);
/// - **не** включать компоненты PK — `find_filtered` допишет их
///   в порядке `#[pk(...)]` сам;
/// - вернуть `true`, если что-то написали (тогда перед PK-компонентами
///   будет поставлена запятая); `false`, если нет.
///
/// Пустой список допустим: тогда `ORDER BY <PK>`.
pub trait SqlOrder<DB: Database = DefaultDatabase> {
    fn push_columns(&self, qb: &mut QueryBuilder<DB>) -> bool;
}

// ---- Композиция фильтров через кортежи ----

impl<DB: Database> SqlFilter<DB> for () {
    fn apply(&self, _qb: &mut QueryBuilder<DB>) {}
}

impl<DB: Database, A, B> SqlFilter<DB> for (A, B)
where
    A: SqlFilter<DB>,
    B: SqlFilter<DB>,
{
    fn apply(&self, qb: &mut QueryBuilder<DB>) {
        self.0.apply(qb);
        self.1.apply(qb);
    }
}

impl<DB: Database, A, B, C> SqlFilter<DB> for (A, B, C)
where
    A: SqlFilter<DB>,
    B: SqlFilter<DB>,
    C: SqlFilter<DB>,
{
    fn apply(&self, qb: &mut QueryBuilder<DB>) {
        self.0.apply(qb);
        self.1.apply(qb);
        self.2.apply(qb);
    }
}

// ---- Пустая сортировка ----

impl<DB: Database> SqlOrder<DB> for () {
    fn push_columns(&self, _qb: &mut QueryBuilder<DB>) -> bool {
        false
    }
}
