use std::borrow::{Borrow, Cow};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::Arc;

use lib_protocol::types::Utf8Bytes;

/// Форматирует строку и возвращает [`SharedStr`] (`Arc<str>` для непустых строк,
/// [`SharedStr::EMPTY`] без аллокаций для пустой строки).
///
/// Доступен как `shared::format!(...)` за счёт реэкспорта скрытого `#[macro_export]`-макроса.
/// Для константных строк без форматирования лучше использовать [`SharedStr::from_static`].
#[macro_export]
#[doc(hidden)]
macro_rules! __shared_str_format {
    ($($arg:tt)*) => {
        $crate::str::shared::SharedStr::from(::std::fmt::format(::core::format_args!($($arg)*)))
    };
}

pub use crate::__shared_str_format as format;

/// Строка с нулевой стоимостью для `&'static str` и O(1) клонированием динамических строк.
#[derive(Clone)]
pub enum SharedStr {
    Static(&'static str),
    Shared(Arc<str>),
    Bytes(Utf8Bytes),
}

impl SharedStr {
    pub const EMPTY: Self = Self::Static("");

    #[inline]
    pub const fn from_static(s: &'static str) -> Self {
        Self::Static(s)
    }

    #[inline]
    pub fn from_fmt(args: fmt::Arguments<'_>) -> Self {
        Self::from(fmt::format(args))
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Static(s) => s,
            Self::Shared(s) => s,
            Self::Bytes(s) => s.as_str(),
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.as_str().is_empty()
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.as_str().len()
    }

    #[inline]
    pub fn into_cow(self) -> Cow<'static, str> {
        match self {
            Self::Static(s) => Cow::Borrowed(s),
            Self::Shared(s) => Cow::Owned(s.to_string()),
            Self::Bytes(s) => Cow::Owned(s.as_str().to_owned()),
        }
    }
}

impl Default for SharedStr {
    #[inline]
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Deref for SharedStr {
    type Target = str;

    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for SharedStr {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl Borrow<str> for SharedStr {
    #[inline]
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl PartialEq for SharedStr {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for SharedStr {}

impl PartialEq<str> for SharedStr {
    #[inline]
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for SharedStr {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for SharedStr {
    #[inline]
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl PartialOrd for SharedStr {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SharedStr {
    #[inline]
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl Hash for SharedStr {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl fmt::Debug for SharedStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for SharedStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), f)
    }
}

impl From<&'static str> for SharedStr {
    #[inline]
    fn from(s: &'static str) -> Self {
        Self::Static(s)
    }
}

impl From<String> for SharedStr {
    #[inline]
    fn from(s: String) -> Self {
        if s.is_empty() {
            Self::EMPTY
        } else {
            Self::Shared(Arc::from(s))
        }
    }
}

impl From<Utf8Bytes> for SharedStr {
    #[inline]
    fn from(s: Utf8Bytes) -> Self {
        Self::Bytes(s)
    }
}

impl From<Arc<str>> for SharedStr {
    #[inline]
    fn from(s: Arc<str>) -> Self {
        Self::Shared(s)
    }
}

impl From<Cow<'static, str>> for SharedStr {
    #[inline]
    fn from(cow: Cow<'static, str>) -> Self {
        match cow {
            Cow::Borrowed(s) => Self::Static(s),
            Cow::Owned(s) => Self::from(s),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_macros::target_test;
    use lib_utils::alloc;
    use rustc_hash::FxHashMap;
    use std::collections::HashSet;

    #[target_test]
    fn utf8_bytes_preserves_backing_and_string_semantics() {
        let text = Utf8Bytes::from(String::from("hello 世界"));
        let pointer = text.as_bytes().as_ptr();
        let shared = SharedStr::from(text);
        assert!(matches!(&shared, SharedStr::Bytes(_)));
        assert_eq!(shared.as_str().as_ptr(), pointer);
        assert_eq!(shared.clone().as_str().as_ptr(), pointer);
        assert_eq!(shared, SharedStr::from_static("hello 世界"));
        let mut set = HashSet::new();
        set.insert(shared);
        assert!(set.contains("hello 世界"));
    }

    #[target_test]
    fn into_cow_preserves_borrowed_and_owned_semantics() {
        assert!(matches!(
            SharedStr::from_static("static").into_cow(),
            Cow::Borrowed("static")
        ));
        for shared in [
            SharedStr::from(String::from("dynamic")),
            SharedStr::from(Utf8Bytes::from_static("dynamic")),
            SharedStr::from(Arc::<str>::from("dynamic")),
        ] {
            assert!(matches!(shared.into_cow(), Cow::Owned(s) if s == "dynamic"));
        }
    }

    fn measure_allocs<F: FnOnce()>(f: F) -> (u64, u64) {
        let before = alloc::tracker::thread_snapshot();
        f();
        let after = alloc::tracker::thread_snapshot();
        (
            after.count.saturating_sub(before.count),
            after.bytes.saturating_sub(before.bytes),
        )
    }

    #[test]
    fn shared_format_builds_shared_str() {
        use crate::str::shared;

        let id = 42u32;
        let s = shared::format!("Пригласить #{id} в звонок");
        assert_eq!(s.as_str(), "Пригласить #42 в звонок");

        let empty = shared::format!("");
        assert!(matches!(empty, SharedStr::Static("")));
        assert!(empty.is_empty());
    }

    #[test]
    fn static_and_shared_equality_and_hash() {
        let a = SharedStr::from("general");
        let b = SharedStr::from(String::from("general"));
        assert_eq!(a, b);
        assert_eq!(a, "general");

        let mut set = HashSet::new();
        set.insert(a);
        assert!(set.contains("general"));
        assert!(set.contains(&b));
    }

    #[test]
    fn static_shared_str_never_allocates() {
        let (allocs, bytes) = measure_allocs(|| {
            let s1 = SharedStr::from_static("Chats");
            let s2 = SharedStr::from("Voice");
            let s3 = s1.clone();
            let s4 = s2.clone();
            assert_eq!(s3.as_str(), "Chats");
            assert_eq!(s4.as_str(), "Voice");
        });
        assert_eq!(allocs, 0);
        assert_eq!(bytes, 0);
    }

    #[test]
    fn cloning_dynamic_shared_str_does_not_allocate() {
        let original = SharedStr::from(String::from("user_message_payload_text"));

        let (allocs, bytes) = measure_allocs(|| {
            let c1 = original.clone();
            let c2 = c1.clone();
            let c3 = c2.clone();
            assert_eq!(c3.as_str(), "user_message_payload_text");
        });

        assert_eq!(allocs, 0);
        assert_eq!(bytes, 0);
    }

    #[test]
    fn map_lookup_by_str_slice_does_not_allocate() {
        let mut map: FxHashMap<SharedStr, u32> = FxHashMap::default();
        map.insert(SharedStr::from_static("main"), 1);
        map.insert(SharedStr::from(String::from("overlay_1")), 2);

        let (allocs, bytes) = measure_allocs(|| {
            assert_eq!(map.get("main"), Some(&1));
            assert_eq!(map.get("overlay_1"), Some(&2));
            assert_eq!(map.get("missing"), None);
        });

        assert_eq!(allocs, 0);
        assert_eq!(bytes, 0);
    }
}
