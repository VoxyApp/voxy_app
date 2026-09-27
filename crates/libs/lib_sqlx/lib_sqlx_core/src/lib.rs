#[cfg(feature = "filter")]
mod filter;

#[cfg(feature = "filter")]
pub use filter::{MAX_PAGE_LIMIT, Page, SqlFilter, SqlOrder};

/// Convert `Self` → `T` for SQL binding.
pub trait AsDb<T>: Sized {
    fn as_db(self) -> T;
}

/// Convert `T` → `Self` from SQL row.
pub trait FromDb<T>: Sized {
    fn from_db(value: T) -> Self;
}

impl<T, U> FromDb<Option<U>> for Option<T>
where
    T: FromDb<U>,
{
    fn from_db(value: Option<U>) -> Self {
        value.map(T::from_db)
    }
}

/// Convert `T` → `Self` from a SQL row.
pub trait TryFromDb<T>: Sized {
    type Error: std::error::Error + Send + Sync + 'static;
    fn try_from_db(value: T) -> Result<Self, Self::Error>;
}

// Blanket для Option
impl<T, U> AsDb<Option<U>> for Option<T>
where
    T: AsDb<U>,
{
    fn as_db(self) -> Option<U> {
        self.map(AsDb::as_db)
    }
}

impl<T, U> TryFromDb<Option<U>> for Option<T>
where
    T: TryFromDb<U>,
{
    type Error = T::Error;

    fn try_from_db(value: Option<U>) -> Result<Self, Self::Error> {
        value.map(T::try_from_db).transpose()
    }
}
