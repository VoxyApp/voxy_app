use std::fmt;
use std::ops::Deref;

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
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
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

impl<const N: usize> AsRef<str> for StackStr<N> {
    #[inline]
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl<const N: usize> PartialEq<str> for StackStr<N> {
    #[inline]
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl<const N: usize> PartialEq<&str> for StackStr<N> {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl<const N: usize> fmt::Display for StackStr<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), f)
    }
}

impl<const N: usize> fmt::Debug for StackStr<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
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
    use lib_utils::alloc;
    use std::fmt::Write;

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
    fn stack_str_formatting_does_not_allocate() {
        let (allocs, bytes) = measure_allocs(|| {
            let mut buf = StackStr::<64>::new();
            write!(buf, "alloc: {}/s | frame: {:02}:{:02}", 0, 12, 34).unwrap();
            assert_eq!(buf.as_str(), "alloc: 0/s | frame: 12:34");

            buf.clear();
            write!(buf, "unread: {}", 42).unwrap();
            assert_eq!(buf.as_str(), "unread: 42");
        });

        assert_eq!(allocs, 0);
        assert_eq!(bytes, 0);
    }

    #[test]
    fn stack_str_utf8_truncation_is_safe() {
        let mut buf = StackStr::<5>::new();
        // 'ф' занимает 2 байта; в 5 байт поместятся только 2 кириллических символа (4 байта)
        write!(buf, "фыва").unwrap();
        assert_eq!(buf.len(), 4);
        assert_eq!(buf.as_str(), "фы");
    }
}
