use lib_crypto::{Result, hash::Sha256Hash, random::TryRandom, secret::Secret32};
use serde::{Deserialize, Serialize};

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResumeHash(Sha256Hash);

impl ResumeHash {
    pub fn validate(&self, secret: &ResumeSecret) -> bool {
        secret.hash() == *self
    }
}

#[derive(lib_codec::MessagePack)]
#[messagepack(transparent)]
#[repr(transparent)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeSecret(#[messagepack(with = crate::codec_adapters::Secret32Codec)] Secret32);

impl ResumeSecret {
    pub fn as_ref(&self) -> &[u8; Secret32::LEN] {
        self.0.as_ref()
    }

    #[inline(always)]
    pub const fn from_secret(secret: Secret32) -> Self {
        Self(secret)
    }

    #[inline(always)]
    pub fn generate() -> Result<Self> {
        Secret32::try_rand().map(Self)
    }

    #[inline(always)]
    pub fn hash(&self) -> ResumeHash {
        ResumeHash(Sha256Hash::from_secret(&self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---------- Инварианты ----------

    #[test]
    fn generate_produces_distinct_secrets() {
        let a = ResumeSecret::generate().unwrap();
        let b = ResumeSecret::generate().unwrap();
        assert_ne!(a.hash(), b.hash());
        assert!(a != b);
    }

    #[test]
    fn validate_fails_for_hash_of_another_secret() {
        let secret_a = ResumeSecret::generate().unwrap();
        let secret_b = ResumeSecret::generate().unwrap();
        // Сценарий: в мапе лежит hash(a), клиент прислал secret(b).
        assert!(!secret_a.hash().validate(&secret_b));
        assert!(!secret_b.hash().validate(&secret_a));
    }

    #[test]
    fn hash_is_deterministic() {
        let secret = ResumeSecret::generate().unwrap();
        assert_eq!(secret.hash(), secret.hash());
    }

    #[test]
    fn secret_deserialize_refuses_human_readable() {
        // Secret32 явно отказывается десериализоваться из JSON
        let err = serde_json::from_str::<ResumeSecret>("\"abab\"").unwrap_err();
        assert!(err.to_string().contains("human-readable"));
    }

    #[test]
    fn hash_differs_for_different_secrets() {
        let a = ResumeSecret(Secret32::from_bytes([0u8; 32]));
        let b = ResumeSecret(Secret32::from_bytes([1u8; 32]));
        assert_ne!(a.hash(), b.hash());
    }

    #[test]
    fn hash_is_stable_across_clones() {
        let original = ResumeSecret::generate().unwrap();
        let h = original.hash();
        let cloned = original.clone();
        assert_eq!(cloned.hash(), h);
        assert_eq!(original, cloned);
    }

    // ---------- validate ----------

    #[test]
    fn validate_succeeds_for_matching_pair() {
        let secret = ResumeSecret::generate().unwrap();
        let hash = secret.hash();
        assert!(hash.validate(&secret));
    }

    #[test]
    fn validate_fails_for_different_secret() {
        let secret_a = ResumeSecret::generate().unwrap();
        let secret_b = ResumeSecret::generate().unwrap();
        assert!(!secret_a.hash().validate(&secret_b));
    }

    #[test]
    fn validate_fails_for_single_bit_flip() {
        // даже 1 бит в secret → другой hash → validate false
        let original = ResumeSecret(Secret32::from_bytes([0u8; 32]));
        let mut bytes = [0u8; 32];
        bytes[31] ^= 0x01;
        let tampered = ResumeSecret(Secret32::from_bytes(bytes));

        assert!(original.hash().validate(&original));
        assert!(!original.hash().validate(&tampered));
        assert!(!tampered.hash().validate(&original));
    }

    #[test]
    fn validate_fails_for_zero_hash() {
        // Sha256Hash::ZERO никогда не должен совпасть ни с одним реальным секретом
        let secret = ResumeSecret::generate().unwrap();
        let zero = ResumeHash(Sha256Hash::ZERO);
        assert!(!zero.validate(&secret));
    }

    // ---------- Serde ----------

    #[test]
    fn secret_serde_roundtrip_binary() {
        // MessagePack: Secret32 сериализуется как bin8(32), ResumeSecret — как newtype,
        // то есть тот же bin8(32) на проводе.
        let secret = ResumeSecret::generate().unwrap();
        let bytes = rmp_serde::to_vec(&secret).unwrap();

        // rmp_serde newtype должен дать bin8(32): 0xc4 0x20 <32 bytes>.
        assert_eq!(bytes[0], 0xC4);
        assert_eq!(bytes[1], 0x20);
        assert_eq!(bytes.len(), 34);

        let back: ResumeSecret = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(secret, back);
        assert_eq!(secret.hash(), back.hash());
    }

    #[test]
    fn secret_serde_refuses_human_readable() {
        // Secret32 явно отказывается сериализоваться в JSON/человекочитаемое.
        // ResumeSecret делегирует в Secret32 (newtype struct), значит тоже должен отказать.
        let secret = ResumeSecret::generate().unwrap();
        assert!(serde_json::to_string(&secret).is_err());
    }

    #[test]
    fn secret_serde_rejects_wrong_length() {
        // bin8(31) должен упасть: Secret32 ждёт ровно 32 байта.
        let mut bytes = vec![0xC4, 0x1F];
        bytes.extend_from_slice(&[0u8; 31]);
        assert!(rmp_serde::from_slice::<ResumeSecret>(&bytes).is_err());
    }

    // ---------- Свойства типов ----------

    #[test]
    fn resume_hash_is_copy_and_usable_after() {
        let hash = ResumeSecret::generate().unwrap().hash();
        let copied = hash; // Copy, не Move
        assert_eq!(hash, copied);
        // оригинал всё ещё валиден:
        let secret = ResumeSecret::generate().unwrap();
        let _ = secret.hash().validate(&secret);
        assert_eq!(copied, copied);
    }
}
