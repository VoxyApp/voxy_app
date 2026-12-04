//! Compile-time-selected SQLx repositories for PostgreSQL (default) or SQLite.
//!
//! SQLite-only consumers use `default-features = false` with `sqlite`,
//! `runtime-tokio`, and optionally `filter`. Runtime and TLS features are separate.
//! Static CRUD retains SQLx compile-time checking: provide a matching
//! `DATABASE_URL` or SQLx offline metadata. Consumers need a direct `sqlx`
//! dependency because SQLx macros emit absolute `::sqlx` paths.
//!
//! Add `#[repo(backend = "sqlite")]` to select SQLite; omission means PostgreSQL.
//! Generated methods accept SQLx's `Executor` for that concrete database:
//! pass `&pool`, `&mut connection`, or `&mut *transaction` (and `&mut *connection`
//! for an acquired pool connection). Transactions remain caller-owned.
//!
//! A composite PK's first component is the existing scope convention.
//! PK mutations include every PK component; scoped reads and indexed lookups
//! bind the scope. `find_filtered` additionally requires `#[db_type]` on that
//! first component, as before. Filter/order implementations can explicitly use
//! `SqlFilter<sqlx::Sqlite>` / `SqlOrder<sqlx::Sqlite>`; the default is PostgreSQL
//! when that feature is enabled, otherwise SQLite in SQLite-only builds.
//!
//! **An executor is not tenant authorization.** Public `find_all` and raw SQL
//! remain unscoped for compatibility. Callers must authorize tenant IDs and
//! choose scoped APIs. No automatic RLS is introduced.
//!
//! Opt in with `#[repo(scoped)]` on a composite-PK repository, then call
//! `Model::scoped(executor, authorized_scope)` to obtain `ScopedModel`. The
//! context has private fields and no executor accessor. Operations consume it;
//! use `context.reborrow().find_by_pk(id).await` for repeated operations. Pool
//! contexts accept `&pool`; connections and transactions accept `&mut connection`
//! and `&mut *transaction`. No executor Clone/Copy bound is imposed. Reborrowing
//! copies only the scope (domain scope types must be Copy; string scopes borrow).
//!
//! Supported bound methods: `find_by_pk`, `exists_by_pk`, `delete_by_pk`,
//! `find_all_in_scope`, `count_in_scope`, annotated `find_by_<field>` and
//! `find_all_by_<field>`, plus `insert` and `update` when generated for the model.
//! Reads retain domain projection behavior. Mutations accept existing New/Update
//! payloads and reject a scope mismatch with `sqlx::Error::InvalidArgument` before
//! executing SQL (database representations must support equality). No raw-row
//! variants, unscoped `find_all`, or arbitrary SQL filter/order callbacks are
//! exposed on the context. Such callbacks can change WHERE semantics and are
//! deliberately not part of this narrow capability API.
//!
//! Scope authorization and database constraints/triggers remain the application
//! responsibility. Pass only the scoped context across the UI boundary, not the
//! executor or constructors. Private fields are a Rust module privacy boundary,
//! not a sandbox against code inside the model module or holders of raw SQL access.
//! One SQLx macro compilation context targets one database URL; compiling both
//! backends' checked repositories together requires appropriate offline metadata.
//!
//! See `tests/README.md` for self-contained, external-database-free validation.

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
pub use lib_sqlx_macro::Repo;

#[cfg(feature = "sqlx")]
pub use sqlx;

/// SQLite fixed-width BLOB decoder. Copies a borrowed driver value directly into
/// an array; no intermediate owned byte buffer is created by this decoder.
#[cfg(feature = "sqlite")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedBlob<const N: usize>(pub [u8; N]);

#[cfg(feature = "sqlite")]
impl<const N: usize> std::ops::Deref for FixedBlob<N> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}

#[cfg(feature = "sqlite")]
impl<const N: usize> std::ops::DerefMut for FixedBlob<N> {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.0
    }
}

#[cfg(feature = "sqlite")]
impl<const N: usize> From<FixedBlob<N>> for [u8; N] {
    fn from(value: FixedBlob<N>) -> Self {
        value.0
    }
}

#[cfg(feature = "sqlite")]
impl<const N: usize> From<Vec<u8>> for FixedBlob<N> {
    fn from(value: Vec<u8>) -> Self {
        let mut arr = [0u8; N];
        let len = value.len().min(N);
        arr[..len].copy_from_slice(&value[..len]);
        Self(arr)
    }
}

#[cfg(feature = "sqlite")]
impl<const N: usize> sqlx::Type<sqlx::Sqlite> for FixedBlob<N> {
    fn type_info() -> sqlx::sqlite::SqliteTypeInfo {
        <[u8] as sqlx::Type<sqlx::Sqlite>>::type_info()
    }
    fn compatible(ty: &sqlx::sqlite::SqliteTypeInfo) -> bool {
        *ty == Self::type_info()
    }
}

#[cfg(feature = "sqlite")]
impl<'r, const N: usize> sqlx::Decode<'r, sqlx::Sqlite> for FixedBlob<N> {
    fn decode(value: sqlx::sqlite::SqliteValueRef<'r>) -> Result<Self, sqlx::error::BoxDynError> {
        use sqlx::ValueRef;
        if value.is_null()
            || !<Self as sqlx::Type<sqlx::Sqlite>>::compatible(value.type_info().as_ref())
        {
            return Err("expected a non-null SQLite BLOB".into());
        }
        let bytes = <&[u8] as sqlx::Decode<sqlx::Sqlite>>::decode(value)?;
        Ok(Self(bytes.try_into()?))
    }
}

#[cfg(feature = "sqlite")]
impl<const N: usize> FromDb<Vec<u8>> for FixedBlob<N> {
    fn from_db(value: Vec<u8>) -> Self {
        let mut arr = [0u8; N];
        let len = value.len().min(N);
        arr[..len].copy_from_slice(&value[..len]);
        Self(arr)
    }
}

#[cfg(feature = "sqlite")]
impl<'q, const N: usize> sqlx::Encode<'q, sqlx::Sqlite> for FixedBlob<N> {
    fn encode_by_ref(
        &self,
        args: &mut <sqlx::Sqlite as sqlx::Database>::ArgumentBuffer,
    ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
        <&[u8] as sqlx::Encode<sqlx::Sqlite>>::encode_by_ref(&&self.0[..], args)
    }
}

#[cfg(all(feature = "core", feature = "sqlite"))]
impl<const N: usize> AsDb<[u8; N]> for FixedBlob<N> {
    fn as_db(self) -> [u8; N] {
        self.0
    }
}

#[cfg(all(feature = "core", feature = "sqlite"))]
impl<const N: usize> FromDb<[u8; N]> for FixedBlob<N> {
    fn from_db(value: [u8; N]) -> Self {
        Self(value)
    }
}
