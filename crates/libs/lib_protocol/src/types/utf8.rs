//! Immutable, shared UTF-8 text backed by bytes.

use std::borrow::Borrow;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::{Deref, Range};
use std::str::Utf8Error;

use bytes::Bytes;

/// Validated UTF-8 with immutable backing storage and O(1) cloning and slicing.
///
/// The backing bytes are private: every constructor either validates UTF-8 or
/// accepts text that is already valid, and slices preserve character boundaries.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Utf8Bytes(Bytes);

impl Utf8Bytes {
    pub const fn from_static(text: &'static str) -> Self {
        Self(Bytes::from_static(text.as_bytes()))
    }

    pub fn as_str(&self) -> &str {
        // SAFETY: constructors establish UTF-8 validity, slicing checks character
        // boundaries, and no API permits mutation of the backing bytes.
        unsafe { std::str::from_utf8_unchecked(&self.0) }
    }

    /// Returns immutable access to the shared backing bytes.
    pub fn as_bytes(&self) -> &Bytes {
        &self.0
    }

    pub fn into_bytes(self) -> Bytes {
        self.0
    }

    /// Shares a byte range of this text without copying.
    ///
    /// # Panics
    /// Panics if the range is out of bounds, reversed, or splits a UTF-8 character.
    pub fn slice(&self, range: Range<usize>) -> Self {
        assert!(
            self.as_str().get(range.clone()).is_some(),
            "invalid UTF-8 text range"
        );
        Self(self.0.slice(range))
    }
}

impl TryFrom<Bytes> for Utf8Bytes {
    type Error = Utf8Error;

    fn try_from(bytes: Bytes) -> Result<Self, Self::Error> {
        std::str::from_utf8(&bytes)?;
        Ok(Self(bytes))
    }
}

impl From<String> for Utf8Bytes {
    fn from(text: String) -> Self {
        Self(Bytes::from(text.into_bytes()))
    }
}

impl From<&str> for Utf8Bytes {
    fn from(text: &str) -> Self {
        Self(Bytes::copy_from_slice(text.as_bytes()))
    }
}

impl Deref for Utf8Bytes {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for Utf8Bytes {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl Borrow<str> for Utf8Bytes {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl Hash for Utf8Bytes {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl fmt::Debug for Utf8Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for Utf8Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), f)
    }
}

impl serde::Serialize for Utf8Bytes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(&self.0, serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Utf8Bytes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = <Bytes as serde::Deserialize>::deserialize(deserializer)?;
        Self::try_from(bytes).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_utils::test::target_test;

    #[target_test]
    fn rejects_invalid_utf8() {
        for bytes in [Bytes::from_static(b"\xff"), Bytes::from_static(b"\xc3")] {
            let error = Utf8Bytes::try_from(bytes).unwrap_err();
            assert_eq!(error.valid_up_to(), 0);
            assert!(!error.to_string().is_empty());
            assert!(!format!("{error:?}").is_empty());
        }
    }

    #[target_test]
    fn checked_construction_preserves_backing() {
        let bytes = Bytes::from(String::from("hello 世界"));
        let pointer = bytes.as_ptr();
        let text = Utf8Bytes::try_from(bytes).unwrap();
        assert_eq!(text.as_bytes().as_ptr(), pointer);
        assert_eq!(text.clone().as_bytes().as_ptr(), pointer);
        assert_eq!(text.into_bytes().as_ptr(), pointer);
    }

    #[target_test]
    fn string_construction_consumes_buffer() {
        let string = String::from("hello 世界");
        let pointer = string.as_ptr();
        let text = Utf8Bytes::from(string);
        assert_eq!(text.as_str(), "hello 世界");
        assert_eq!(text.as_bytes().as_ptr(), pointer);
        assert_eq!(format!("{text}"), "hello 世界");
        assert_eq!(format!("{text:?}"), "\"hello 世界\"");
    }

    #[target_test]
    fn multibyte_slice_shares_backing() {
        let text = Utf8Bytes::from(String::from("aé界z"));
        let slice = text.slice(1..6);
        assert_eq!(slice.as_str(), "é界");
        assert_eq!(slice.as_bytes().as_ptr(), text.as_bytes()[1..].as_ptr());
        assert_eq!(text.slice(3..3).as_str(), "");
    }

    #[target_test]
    #[should_panic(expected = "invalid UTF-8 text range")]
    fn slice_rejects_split_character() {
        Utf8Bytes::from_static("aé界z").slice(1..2);
    }

    #[target_test]
    #[should_panic(expected = "invalid UTF-8 text range")]
    fn slice_rejects_out_of_bounds() {
        Utf8Bytes::from_static("abc").slice(0..4);
    }

    #[cfg(feature = "codec")]
    #[target_test]
    fn serde_binary_roundtrip_and_validation() {
        let text = Utf8Bytes::from_static("hello 世界");
        let encoded = rmp_serde::to_vec(&text).unwrap();
        // MessagePack bin8, not a string or an array of integers.
        assert_eq!(encoded[0], 0xc4);
        let decoded: Utf8Bytes = rmp_serde::from_slice(&encoded).unwrap();
        assert_eq!(decoded, text);
        let invalid = rmp_serde::to_vec(&Bytes::from_static(b"\xff")).unwrap();
        assert!(rmp_serde::from_slice::<Utf8Bytes>(&invalid).is_err());
    }
}
