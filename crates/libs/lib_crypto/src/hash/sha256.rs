use rand::{TryRng, rngs::SysRng};

use crate::{random::TryRandom, secret::Secret32};

pub type Sha256Bytes = [u8; Sha256Hash::LEN];

/// SHA-256 хэш фиксированного размера.
///
/// Хранится как `[u8; 32]` в порядке, в котором его выдаёт `Sha256::digest` —
/// без endianness-нормализации. Это важно: `as_bytes()` возвращает ровно то,
/// что пришло из `Sha256::digest`, на любой архитектуре.
#[derive(Clone, Copy, Eq, Hash)]
pub struct Sha256Hash(Sha256Bytes);

impl Sha256Hash {
    pub const LEN: usize = 32;
    pub const ZERO: Self = Self([0; Self::LEN]);

    pub const fn from_bytes(bytes: &Sha256Bytes) -> Self {
        Self(*bytes)
    }

    pub const fn from_slice(slice: &[u8]) -> crate::Result<Self> {
        if slice.len() != Self::LEN {
            return Err(crate::Error::InvalidSha256HashLength(slice.len()));
        }
        let mut arr = [0u8; Self::LEN];
        let mut i = 0;
        while i < Self::LEN {
            arr[i] = slice[i];
            i += 1;
        }
        Ok(Self(arr))
    }

    pub const fn as_bytes(&self) -> &Sha256Bytes {
        &self.0
    }

    pub const fn as_bytes_array(&self) -> Sha256Bytes {
        self.0
    }

    pub fn from_data(data: &[u8]) -> Self {
        use sha2::{Digest, Sha256};
        let hash: Sha256Bytes = Sha256::digest(data).into();
        Self(hash)
    }

    pub fn from_secret(secret: &Secret32) -> Self {
        Self::from_data(secret.as_ref())
    }

    pub fn verify(&self, secret: &Secret32) -> bool {
        use sha2::{Digest, Sha256};
        let computed: Sha256Bytes = Sha256::digest(secret.as_ref()).into();
        self == &computed
    }
}

impl PartialEq for Sha256Hash {
    /// Constant-time comparison.
    fn eq(&self, other: &Self) -> bool {
        use subtle::ConstantTimeEq;
        self.0.ct_eq(&other.0).into()
    }
}

impl PartialEq<Sha256Bytes> for Sha256Hash {
    /// Constant-time comparison.
    fn eq(&self, other: &Sha256Bytes) -> bool {
        use subtle::ConstantTimeEq;
        self.0.ct_eq(other).into()
    }
}

impl From<Sha256Bytes> for Sha256Hash {
    fn from(bytes: Sha256Bytes) -> Self {
        Self::from_bytes(&bytes)
    }
}

impl From<&Sha256Bytes> for Sha256Hash {
    fn from(bytes: &Sha256Bytes) -> Self {
        Self::from_bytes(bytes)
    }
}

impl std::fmt::Debug for Sha256Hash {
    /// Fingerprint: первые и последние 4 байта hex. Полный hex — через `Display`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let b = &self.0;
        write!(
            f,
            "Sha256Hash({:02x}{:02x}{:02x}{:02x}…{:02x}{:02x}{:02x}{:02x})",
            b[0], b[1], b[2], b[3], b[28], b[29], b[30], b[31],
        )
    }
}

impl std::fmt::Display for Sha256Hash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", hex::encode(self.0))
    }
}

impl Default for Sha256Hash {
    fn default() -> Self {
        Self::ZERO
    }
}

impl serde::Serialize for Sha256Hash {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        if serializer.is_human_readable() {
            serializer.serialize_str(&hex::encode(self.0))
        } else {
            serializer.serialize_bytes(&self.0)
        }
    }
}

impl<'de> serde::Deserialize<'de> for Sha256Hash {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Sha256Hash;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("32 bytes as hex string or byte array")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                let bytes = hex::decode(v).map_err(|_| E::custom("invalid hex"))?;
                let arr: Sha256Bytes = bytes.try_into().map_err(|v: Vec<u8>| {
                    E::custom(format!(
                        "invalid length: expected 32 bytes, got {}",
                        v.len()
                    ))
                })?;
                Ok(Sha256Hash(arr))
            }

            fn visit_bytes<E: serde::de::Error>(self, v: &[u8]) -> Result<Self::Value, E> {
                let arr: Sha256Bytes = v.try_into().map_err(|_| {
                    E::custom(format!(
                        "invalid length: expected 32 bytes, got {}",
                        v.len()
                    ))
                })?;
                Ok(Sha256Hash(arr))
            }

            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Self::Value, E> {
                self.visit_str(&v)
            }
        }

        if deserializer.is_human_readable() {
            deserializer.deserialize_str(Visitor)
        } else {
            deserializer.deserialize_bytes(Visitor)
        }
    }
}

impl TryRandom for Sha256Hash {
    fn try_rand() -> crate::Result<Self> {
        let mut bytes = [0u8; Self::LEN];
        SysRng.try_fill_bytes(&mut bytes)?;
        Ok(Self(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_roundtrip() {
        let original: Sha256Bytes = [
            1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
            24, 25, 26, 27, 28, 29, 30, 31, 32,
        ];

        let hash = Sha256Hash::from_bytes(&original);
        assert_eq!(&original[..], &hash.as_bytes()[..]);
    }

    #[test]
    fn test_messagepack_serialization() {
        let hash = Sha256Hash::try_rand().expect("sha256hash gen failed");

        let bytes = rmp_serde::to_vec(&hash).unwrap();

        assert_eq!(bytes[0], 0xc4, "Должен быть bin8");
        assert_eq!(bytes[1], 32, "Длина 32 байта");
        assert_eq!(&bytes[2..], hash.as_bytes());

        let deserialized: Sha256Hash = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(hash, deserialized);
    }

    #[test]
    fn test_from_secret_and_verify() {
        let secret = Secret32::from_bytes([42u8; 32]);
        let hash = Sha256Hash::from_secret(&secret);

        assert!(hash.verify(&secret));

        let wrong_secret = Secret32::from_bytes([43u8; 32]);
        assert!(!hash.verify(&wrong_secret));
    }

    #[test]
    fn test_serde_json() {
        let secret = Secret32::from_bytes([1u8; 32]);
        let hash = Sha256Hash::from_secret(&secret);
        let json = serde_json::to_string(&hash).unwrap();
        let deserialized: Sha256Hash = serde_json::from_str(&json).unwrap();

        assert_eq!(hash, deserialized);
    }

    #[test]
    fn test_debug_is_fingerprint() {
        let hash = Sha256Hash::from_bytes(&[0xAB; 32]);
        let s = format!("{hash:?}");
        assert_eq!(s, "Sha256Hash(abababab…abababab)");
        assert!(
            !s.contains(&"abababababababab".to_string()),
            "не полный hex в Debug"
        );
    }

    #[test]
    fn test_display_is_full_hex() {
        let hash = Sha256Hash::from_bytes(&[0xAB; 32]);
        let s = format!("{hash}");
        assert_eq!(s.len(), 64);
        assert_eq!(s, "ab".repeat(32));
    }
}
