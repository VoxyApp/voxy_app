use std::borrow::{Borrow, Cow};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::Arc;

/// Строка с нулевой стоимостью для `&'static str` и O(1) клонированием (`Arc<str>`) для динамических строк.
#[derive(Clone)]
pub enum SharedStr {
    Static(&'static str),
    Shared(Arc<str>),
}

impl SharedStr {
    pub const EMPTY: Self = Self::Static("");

    #[inline]
    pub const fn from_static(s: &'static str) -> Self {
        Self::Static(s)
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Static(s) => s,
            Self::Shared(s) => s,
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

impl From<SharedStr> for egui::WidgetText {
    #[inline]
    fn from(s: SharedStr) -> Self {
        egui::WidgetText::from(s.as_str())
    }
}

impl From<&SharedStr> for egui::WidgetText {
    #[inline]
    fn from(s: &SharedStr) -> Self {
        egui::WidgetText::from(s.as_str())
    }
}

impl From<SharedStr> for egui::RichText {
    #[inline]
    fn from(s: SharedStr) -> Self {
        egui::RichText::new(s.as_str())
    }
}

impl From<&SharedStr> for egui::RichText {
    #[inline]
    fn from(s: &SharedStr) -> Self {
        egui::RichText::new(s.as_str())
    }
}

/// Стековый строковый буфер фиксированной ёмкости для форматирования без аллокаций в куче.
pub struct StackStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Default for StackStr<N> {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> StackStr<N> {
    #[inline]
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        // Безопасно: записываем только валидный UTF-8 через fmt::Write
        unsafe { std::str::from_utf8_unchecked(&self.buf[..self.len]) }
    }
}

impl<const N: usize> Deref for StackStr<N> {
    type Target = str;

    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl<const N: usize> fmt::Write for StackStr<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let rem = N - self.len;
        let bytes = s.as_bytes();
        let copy_len = if bytes.len() <= rem {
            bytes.len()
        } else {
            let mut end = rem;
            while end > 0 && !s.is_char_boundary(end) {
                end -= 1;
            }
            end
        };
        self.buf[self.len..self.len + copy_len].copy_from_slice(&bytes[..copy_len]);
        self.len += copy_len;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc::{self, tracker};
    use rustc_hash::FxHashMap;
    use std::collections::HashSet;
    use std::fmt::Write;
    use std::sync::Mutex;

    #[global_allocator]
    static TEST_ALLOCATOR: alloc::tracker::CountingAllocator = alloc::tracker::CountingAllocator;

    fn measure_allocs<F: FnOnce()>(f: F) -> (u64, u64) {
        // Прогреваем TLS текущего потока до начала замера
        let before = alloc::tracker::thread_snapshot();
        f();
        let after = alloc::tracker::thread_snapshot();
        (
            after.count.saturating_sub(before.count),
            after.bytes.saturating_sub(before.bytes),
        )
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
        assert_eq!(allocs, 0, "Static SharedStr не должен аллоцировать");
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

        assert_eq!(
            allocs, 0,
            "Клонирование SharedStr::Shared должно только инкрементировать Arc"
        );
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

        assert_eq!(
            allocs, 0,
            "Поиск по &str через Borrow<str> не должен аллоцировать"
        );
        assert_eq!(bytes, 0);
    }

    #[test]
    fn stack_str_formatting_does_not_allocate() {
        let (allocs, bytes) = measure_allocs(|| {
            let mut buf = StackStr::<64>::new();
            write!(buf, "alloc: {}/s | frame: {:02}:{:02}", 0, 12, 34).unwrap();
            assert_eq!(buf.as_str(), "alloc: 0/s | frame: 12:34");

            buf.clear();
            write!(buf, "unread: {}", 42).unwrap();
            assert_eq!(buf.as_str(), "unread: 42");
        });

        assert_eq!(
            allocs, 0,
            "StackStr не должен обращаться к куче при форматировании"
        );
        assert_eq!(bytes, 0);
    }
}
