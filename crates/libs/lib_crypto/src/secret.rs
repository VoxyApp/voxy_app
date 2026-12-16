// lib_crypto/src/secret.rs

use std::fmt;

use rand::{TryRng, rngs::SysRng};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, Visitor},
};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::random::TryRandom;

impl<const N: usize> lib_codec::WireEncode for Secret<N> {
    #[inline]
    fn encode_wire(&self, w: &mut lib_codec::Writer) -> lib_codec::WireResult<()> {
        w.write_bin(&self.0);
        Ok(())
    }
}

impl<const N: usize> lib_codec::WireDecode for Secret<N> {
    #[inline]
    fn decode_wire(r: &mut lib_codec::Reader<'_>) -> lib_codec::WireResult<Self> {
        let bytes = r.read_bin()?;
        if bytes.len() != N {
            return Err(lib_codec::WireError::new(
                lib_codec::WireErrorKind::UnexpectedEof,
                r.position(),
            ));
        }
        let mut secret = Self::zeroed();
        secret.0.copy_from_slice(&bytes);
        Ok(secret)
    }
}

pub type Secret8 = Secret<8>;
pub type Secret16 = Secret<16>;
pub type Secret32 = Secret<32>;
pub type Secret64 = Secret<64>;
pub type Secret128 = Secret<128>;

/// N-байтный секрет с затиранием при drop.
///
/// Хешируется через `Sha256Hash::from_secret` / `Blake3Hash::from_secret`.
/// Для удобства есть алиасы `Secret8`, `Secret16`, `Secret32`, `Secret64`, `Secret128`.
#[repr(transparent)]
#[derive(Clone, Eq, Zeroize, ZeroizeOnDrop)]
pub struct Secret<const N: usize>(pub(crate) [u8; N]);

impl<const N: usize> PartialEq for Secret<N> {
    /// Constant-time comparison.
    fn eq(&self, other: &Self) -> bool {
        use subtle::ConstantTimeEq;
        self.0.ct_eq(&other.0).into()
    }
}

impl<const N: usize> Secret<N> {
    pub const LEN: usize = N;

    pub const fn len(&self) -> usize {
        Self::LEN
    }

    pub const fn zeroed() -> Self {
        Self([0; N])
    }

    pub const fn from_bytes(bytes: [u8; N]) -> Self {
        Self(bytes)
    }

    pub fn from_slice(slice: &[u8]) -> crate::Result<Self> {
        if slice.len() != N {
            return Err(crate::Error::InvalidSecretLength {
                expected: N,
                got: slice.len(),
            });
        }
        let mut secret = Self::zeroed();
        secret.0.copy_from_slice(slice);
        Ok(secret)
    }

    pub const fn as_ref(&self) -> &[u8; N] {
        &self.0
    }
}

impl<const N: usize> From<[u8; N]> for Secret<N> {
    fn from(bytes: [u8; N]) -> Self {
        Self::from_bytes(bytes)
    }
}

impl<const N: usize> From<&[u8; N]> for Secret<N> {
    fn from(bytes: &[u8; N]) -> Self {
        let mut secret = Self::zeroed();
        secret.0.copy_from_slice(bytes);
        secret
    }
}

impl<const N: usize> TryRandom for Secret<N> {
    fn try_rand() -> crate::Result<Self> {
        let mut secret = Self::zeroed();
        SysRng.try_fill_bytes(&mut secret.0)?;
        Ok(secret)
    }
}

impl<const N: usize> Default for Secret<N> {
    fn default() -> Self {
        Self::zeroed()
    }
}

impl<const N: usize> std::fmt::Debug for Secret<N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret<{}>(<redacted>)", N)
    }
}

impl<const N: usize> Serialize for Secret<N> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            return Err(serde::ser::Error::custom(
                "refusing to serialize Secret in human-readable format",
            ));
        }

        serializer.serialize_bytes(&self.0)
    }
}

impl<'de, const N: usize> Deserialize<'de> for Secret<N> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        if deserializer.is_human_readable() {
            return Err(de::Error::custom(
                "refusing to deserialize Secret from human-readable format",
            ));
        }

        struct SecretVisitor<const N: usize>;

        impl<'de, const N: usize> Visitor<'de> for SecretVisitor<N> {
            type Value = Secret<N>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "exactly {} bytes for Secret<{}>", N, N)
            }

            fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Self::Value, E> {
                if v.len() != N {
                    return Err(E::invalid_length(v.len(), &self));
                }
                let mut secret = Secret::<N>::zeroed();
                secret.0.copy_from_slice(v);
                Ok(secret)
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: de::SeqAccess<'de>,
            {
                let mut secret = Secret::<N>::zeroed();
                for (i, slot) in secret.0.iter_mut().enumerate() {
                    *slot = seq
                        .next_element()?
                        .ok_or_else(|| de::Error::invalid_length(i, &self))?;
                }
                if seq.next_element::<u8>()?.is_some() {
                    return Err(de::Error::invalid_length(N + 1, &self));
                }
                Ok(secret)
            }
        }

        deserializer.deserialize_bytes(SecretVisitor::<N>)
    }
}

#[cfg(test)]
mod tests {
    use crate::secret::Secret32;

    #[test]
    fn serialize_json_refused() {
        let s = Secret32::from_bytes([0xAB; 32]);
        let err = serde_json::to_string(&s).unwrap_err();
        assert!(err.to_string().contains("human-readable"));
    }

    #[test]
    fn deserialize_json_refused() {
        let err = serde_json::from_str::<Secret32>("\"abab\"").unwrap_err();
        assert!(err.to_string().contains("human-readable"));
    }

    #[test]
    fn serialize_rmp_ok() {
        let s = Secret32::from_bytes([0xAB; 32]);
        let bytes = rmp_serde::to_vec(&s).unwrap();
        assert_eq!(bytes[0], 0xC4);
        assert_eq!(bytes[1], 0x20);
        assert_eq!(bytes.len(), 34);
    }

    #[test]
    fn rmp_roundtrip() {
        let s = Secret32::from_bytes([0xAB; 32]);
        let bytes = rmp_serde::to_vec(&s).unwrap();
        let back: Secret32 = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn wrong_length_rejected() {
        let mut v = vec![0xC4, 0x1F];
        v.extend_from_slice(&[0u8; 31]);
        assert!(rmp_serde::from_slice::<Secret32>(&v).is_err());
    }
}
