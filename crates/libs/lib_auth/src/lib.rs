use grapple_utils::b64u;
use lib_crypto::{hash::Sha256Hash, random::TryRandom};
use lib_protocol::bytes::Bytes;
use paste::paste;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

pub mod client;
pub mod errors;
pub mod token;

mod error;

pub mod protocol {
    pub use lib_protocol::*;
}

pub mod utils {
    pub use lib_utils::*;
}

#[cfg(feature = "redis")]
use grapple_db::redis;

pub use error::{Error, Result};
use lib_crypto::secret::Secret;

macro_rules! define_binary_type {
    ($name:ident, $size:expr) => {
        paste! {
            #[repr(transparent)]
            #[derive(Debug, Clone, PartialEq, Eq)]
            pub struct $name(pub Secret<$size>);

            #[cfg(feature = "redis")]
            impl redis::ToRedisArgs for $name {
                fn write_redis_args<W>(&self, out: &mut W)
                where
                    W: ?Sized + redis::RedisWrite,
                {
                    out.write_arg(self.0.as_ref())
                }
            }

            #[cfg(feature = "redis")]
            impl redis::FromRedisValue for $name {
                fn from_redis_value(v: &redis::Value) -> redis::RedisResult<Self> {
                    match v {
                        redis::Value::BulkString(bytes) if bytes.len() == $size => {
                            let mut arr = [0u8; $size];
                            arr.copy_from_slice(bytes);
                            Ok($name(Secret::from_bytes(arr)))
                        }
                        redis::Value::BulkString(bytes) => Err(redis::RedisError::from((
                            redis::ErrorKind::TypeError,
                            concat!("Invalid ", stringify!($name), " length"),
                            format!("expected {} bytes, got {}", $size, bytes.len()),
                        ))),
                        _ => Err(redis::RedisError::from((
                            redis::ErrorKind::TypeError,
                            concat!("Invalid ", stringify!($name), " format"),
                            format!("expected binary data (BulkString with {} bytes)", $size),
                        ))),
                    }
                }
            }

            impl Serialize for $name {
                fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
                where
                    S: Serializer,
                {
                    if serializer.is_human_readable() {
                        serializer.serialize_str(&self.to_base64())
                    } else {
                        serializer.serialize_bytes(self.0.as_ref())
                    }
                }
            }

            impl<'de> Deserialize<'de> for $name {
                fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
                where
                    D: Deserializer<'de>,
                {
                    struct Visitor;

                    impl<'de> serde::de::Visitor<'de> for Visitor {
                        type Value = $name;

                        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                            write!(formatter, "{} bytes as base64 or raw bytes", $size)
                        }

                        fn visit_str<E: serde::de::Error>(
                            self,
                            v: &str,
                        ) -> std::result::Result<$name, E> {
                            let bytes = b64u::decode(v).map_err(|_| E::custom("invalid base64"))?;
                            if bytes.len() != $size {
                                return Err(E::custom(format!(
                                    "expected {} bytes, got {}",
                                    $size,
                                    bytes.len()
                                )));
                            }
                            let mut arr = [0u8; $size];
                            arr.copy_from_slice(&bytes);
                            Ok($name(Secret::from_bytes(arr)))
                        }

                        fn visit_bytes<E: serde::de::Error>(
                            self,
                            v: &[u8],
                        ) -> std::result::Result<$name, E> {
                            if v.len() != $size {
                                return Err(E::custom(format!(
                                    "expected {} bytes, got {}",
                                    $size,
                                    v.len()
                                )));
                            }
                            let mut arr = [0u8; $size];
                            arr.copy_from_slice(v);
                            Ok($name(Secret::from_bytes(arr)))
                        }
                    }

                    if deserializer.is_human_readable() {
                        deserializer.deserialize_str(Visitor)
                    } else {
                        deserializer.deserialize_bytes(Visitor)
                    }
                }
            }

            impl $name {
                pub fn to_base64(&self) -> String {
                    b64u::encode(self.0.as_ref())
                }

                pub fn from_base64(s: &str) -> Result<Self> {
                    let bytes = b64u::decode(s)
                        .map_err(|_| errors::FormatError::[<$name Decode>])?;
                    if bytes.len() != $size {
                        return Err(errors::FormatError::[<$name InvalidLength>].into());
                    }
                    let mut arr = [0u8; $size];
                    arr.copy_from_slice(&bytes);
                    Ok($name(Secret::from_bytes(arr)))
                }

                pub fn to_hex(&self) -> String {
                    lib_crypto::hex::encode(self.0.as_ref())
                }

                pub fn from_hex(s: &str) -> Result<Self> {
                    let bytes = lib_crypto::hex::decode(s)
                        .map_err(|_| errors::FormatError::[<$name Decode>])?;
                    if bytes.len() != $size {
                        return Err(errors::FormatError::[<$name InvalidLength>].into());
                    }
                    let mut arr = [0u8; $size];
                    arr.copy_from_slice(&bytes);
                    Ok($name(Secret::from_bytes(arr)))
                }

                pub const fn as_ref(&self) -> &[u8] {
                    self.0.as_ref()
                }
            }

            impl lib_crypto::random::TryRandom for $name {
                fn try_rand() -> lib_crypto::Result<Self> {
                    Secret::<$size>::try_rand().map($name)
                }
            }
        }
    };
}

define_binary_type!(State, 16);
define_binary_type!(Code, 16);
define_binary_type!(Nonce, 16);
define_binary_type!(CodeVerifier, 32);
define_binary_type!(CodeChallenge, 32);
define_binary_type!(ClientSecret, 32);

// region:    --- Code Challenge Method

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq)]
pub enum CodeChallengeMethod {
    S256,
}

#[allow(unused)]
impl CodeChallengeMethod {
    pub fn as_str(&self) -> &str {
        match self {
            CodeChallengeMethod::S256 => "S256",
        }
    }

    /// Returns (code_verifier, code_challenge)
    pub fn generate(&self) -> Result<(CodeVerifier, CodeChallenge)> {
        match self {
            CodeChallengeMethod::S256 => {
                let verifier = CodeVerifier::try_rand()?;
                let challenge = CodeChallenge::from_verifier(&verifier);
                Ok((verifier, challenge))
            }
        }
    }

    pub fn verify(&self, verifier: &CodeVerifier, challenge: &CodeChallenge) -> bool {
        match self {
            CodeChallengeMethod::S256 => {
                let expected = CodeChallenge::from_verifier(verifier);
                expected == *challenge
            }
        }
    }
}

impl From<Sha256Hash> for CodeChallenge {
    fn from(hash: Sha256Hash) -> Self {
        CodeChallenge(Secret::from_bytes(hash.as_bytes_array()))
    }
}

impl From<CodeChallenge> for Sha256Hash {
    fn from(challenge: CodeChallenge) -> Self {
        Sha256Hash::from_bytes(challenge.0.as_ref())
    }
}

// endregion: --- Code Challenge Method

// region:    --- Response Type

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
pub enum ResponseType {
    #[default]
    #[serde(rename = "code")]
    Code,
    #[serde(rename = "code id_token")]
    CodeAndIdToken,
}

impl ResponseType {
    pub const fn as_str(&self) -> &str {
        match self {
            ResponseType::Code => "code",
            ResponseType::CodeAndIdToken => "code id_token",
        }
    }

    pub const fn needs_pkce(&self) -> bool {
        matches!(self, ResponseType::Code | ResponseType::CodeAndIdToken)
    }

    pub const fn needs_nonce(&self) -> bool {
        matches!(self, ResponseType::CodeAndIdToken)
    }
}

// endregion: --- Response Type

// region:    --- Prompt

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Prompt {
    #[serde(rename = "none")]
    None,
    #[default]
    #[serde(rename = "submit")]
    Submit,
    #[serde(rename = "login")]
    Login,
}

impl Prompt {
    pub const fn as_str(&self) -> &str {
        match self {
            Prompt::None => "none",
            Prompt::Submit => "submit",
            Prompt::Login => "login",
        }
    }
}

// endregion: --- Prompt

// region:    --- GrantType

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub enum GrantType {
    #[default]
    #[serde(rename = "authorization_code")]
    AuthorizationCode,
    #[serde(rename = "client_credentials")]
    ClientCredentials,
    #[serde(rename = "refresh_token")]
    RefreshToken,
}

// endregion: --- GrantType

// region:    --- TokenType

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub enum TokenType {
    #[default]
    #[serde(rename = "Bearer")]
    Bearer,
}

// endregion: --- TokenType

/// RedirectUri как Bytes с удобными методами
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectUri(pub Bytes);

impl RedirectUri {
    pub fn from_str(redirect_uri: &str) -> Self {
        Self(Bytes::copy_from_slice(redirect_uri.as_bytes()))
    }

    pub fn as_str(&self) -> Result<&str> {
        std::str::from_utf8(&self.0).map_err(|_| errors::FormatError::InvalidRedirectUri.into())
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn into_bytes(self) -> Bytes {
        self.0
    }
}

// Сериализация в String для URL
impl Serialize for RedirectUri {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let s = self
            .as_str()
            .map_err(|_| serde::ser::Error::custom("Invalid UTF-8 in redirect_uri"))?;
        serializer.serialize_str(s)
    }
}

impl<'de> Deserialize<'de> for RedirectUri {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct RedirectUriVisitor;

        impl<'de> serde::de::Visitor<'de> for RedirectUriVisitor {
            type Value = RedirectUri;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a string or bytes containing a redirect URI")
            }

            // Самый эффективный вариант - берем байты напрямую!
            fn visit_bytes<E>(self, v: &[u8]) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(RedirectUri(Bytes::copy_from_slice(v)))
            }

            fn visit_borrowed_bytes<E>(self, v: &'de [u8]) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(RedirectUri(Bytes::copy_from_slice(v)))
            }

            fn visit_str<E>(self, v: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(RedirectUri(Bytes::copy_from_slice(v.as_bytes())))
            }

            fn visit_borrowed_str<E>(self, v: &'de str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(RedirectUri(Bytes::copy_from_slice(v.as_bytes())))
            }

            // На случай если придет строка
            fn visit_string<E>(self, v: String) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(RedirectUri(Bytes::from(v)))
            }
        }

        deserializer.deserialize_any(RedirectUriVisitor)
    }
}

// ==================== HELPER METHODS ====================

impl CodeVerifier {
    pub fn to_challenge(&self) -> CodeChallenge {
        CodeChallenge::from_verifier(self)
    }
}

impl CodeChallenge {
    pub fn to_sha256(&self) -> Sha256Hash {
        Sha256Hash::from_bytes(self.0.as_ref())
    }

    pub fn from_sha256(hash: Sha256Hash) -> Self {
        CodeChallenge(Secret::from_bytes(hash.as_bytes_array()))
    }

    /// RFC 7636 §4.2:
    /// `code_challenge = BASE64URL-ENCODE(SHA256(ASCII(code_verifier)))`
    ///
    /// Хэшируется **base64url-строка** верификатора (то, что клиент реально
    /// отправляет на auth-сервер), а не сырые 32 байта энтропии.
    pub fn from_verifier(verifier: &CodeVerifier) -> Self {
        let verifier_string = b64u::encode(verifier.0.as_ref());
        let hash = Sha256Hash::from_data(verifier_string.as_bytes());
        Self::from_sha256(hash)
    }

    pub fn verify(&self, verifier: &CodeVerifier) -> bool {
        Self::from_verifier(verifier) == *self
    }
}

// ==================== ТЕСТЫ ====================
#[cfg(test)]
mod tests {
    use super::*;
    use lib_protocol::codec::rmp_serde::{from_slice, to_vec};

    #[test]
    fn test_state_serialization_json() {
        let original = State::try_rand().unwrap();

        // JSON как base64
        let json = serde_json::to_string(&original).unwrap();
        println!("State JSON: {}", json);

        // Должно быть в кавычках
        assert!(json.starts_with('"') && json.ends_with('"'));

        let deserialized: State = serde_json::from_str(&json).unwrap();
        assert_eq!(original.0, deserialized.0);
    }

    #[test]
    fn test_state_serialization_messagepack() {
        let original = State::try_rand().unwrap();

        let bytes = to_vec(&original).unwrap();
        println!("State MessagePack bytes: {:02x?}", bytes);

        // Должно быть bin8 (0xc4) с 16 байтами
        assert_eq!(bytes[0], 0xc4, "Expected bin8");
        assert_eq!(bytes[1], 16, "Expected 16 bytes");

        let deserialized: State = from_slice(&bytes).unwrap();
        assert_eq!(original.0, deserialized.0);
    }

    #[test]
    fn test_code_serialization_json() {
        let original = Code::try_rand().unwrap();

        // Code как base64
        let json = serde_json::to_string(&original).unwrap();
        println!("Code JSON: {}", json);

        // Должно быть в кавычках
        assert!(json.starts_with('"') && json.ends_with('"'));

        let deserialized: Code = serde_json::from_str(&json).unwrap();
        assert_eq!(original.0, deserialized.0);
    }

    #[test]
    fn test_nonce_serialization_json() {
        let original = Nonce::try_rand().unwrap();

        // Nonce как base64
        let json = serde_json::to_string(&original).unwrap();
        println!("Nonce JSON: {}", json);

        assert!(json.starts_with('"') && json.ends_with('"'));

        let deserialized: Nonce = serde_json::from_str(&json).unwrap();
        assert_eq!(original.0, deserialized.0);
    }

    #[test]
    fn test_verifier_serialization_json() {
        let original = CodeVerifier::try_rand().unwrap();

        let json = serde_json::to_string(&original).unwrap();
        println!("CodeVerifier JSON: {}", json);

        assert!(json.starts_with('"') && json.ends_with('"'));

        let decoded = b64u::decode(json.trim_matches('"')).unwrap();
        assert_eq!(decoded.len(), 32);

        let deserialized: CodeVerifier = serde_json::from_str(&json).unwrap();
        assert_eq!(original.0, deserialized.0);
    }

    #[test]
    fn test_serde_roundtrip_all_types() {
        let state = State::try_rand().unwrap();
        let code = Code::try_rand().unwrap();
        let nonce = Nonce::try_rand().unwrap();
        let verifier = CodeVerifier::try_rand().unwrap();
        let challenge = CodeChallenge::try_rand().unwrap();
        let secret = ClientSecret::try_rand().unwrap();

        // JSON roundtrip
        let state_json = serde_json::to_string(&state).unwrap();
        let code_json = serde_json::to_string(&code).unwrap();
        let nonce_json = serde_json::to_string(&nonce).unwrap();
        let verifier_json = serde_json::to_string(&verifier).unwrap();
        let challenge_json = serde_json::to_string(&challenge).unwrap();
        let secret_json = serde_json::to_string(&secret).unwrap();

        // Проверяем что все строки в кавычках
        assert!(state_json.starts_with('"') && state_json.ends_with('"'));
        assert!(code_json.starts_with('"') && code_json.ends_with('"'));
        assert!(nonce_json.starts_with('"') && nonce_json.ends_with('"'));
        assert!(verifier_json.starts_with('"') && verifier_json.ends_with('"'));
        assert!(challenge_json.starts_with('"') && challenge_json.ends_with('"'));
        assert!(secret_json.starts_with('"') && secret_json.ends_with('"'));

        assert_eq!(state, serde_json::from_str(&state_json).unwrap());
        assert_eq!(code, serde_json::from_str(&code_json).unwrap());
        assert_eq!(nonce, serde_json::from_str(&nonce_json).unwrap());
        assert_eq!(verifier, serde_json::from_str(&verifier_json).unwrap());
        assert_eq!(challenge, serde_json::from_str(&challenge_json).unwrap());
        assert_eq!(secret, serde_json::from_str(&secret_json).unwrap());

        // MessagePack roundtrip
        let state_mp = to_vec(&state).unwrap();
        let code_mp = to_vec(&code).unwrap();
        let nonce_mp = to_vec(&nonce).unwrap();
        let verifier_mp = to_vec(&verifier).unwrap();
        let challenge_mp = to_vec(&challenge).unwrap();
        let secret_mp = to_vec(&secret).unwrap();

        assert_eq!(state, from_slice(&state_mp).unwrap());
        assert_eq!(code, from_slice(&code_mp).unwrap());
        assert_eq!(nonce, from_slice(&nonce_mp).unwrap());
        assert_eq!(verifier, from_slice(&verifier_mp).unwrap());
        assert_eq!(challenge, from_slice(&challenge_mp).unwrap());
        assert_eq!(secret, from_slice(&secret_mp).unwrap());
    }

    // ============ PKCE: RFC 7636 Appendix B (known-answer) ============

    #[test]
    fn rfc7636_appendix_b_verifier_decodes() {
        let verifier =
            CodeVerifier::from_base64("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap();
        assert_eq!(verifier.0.as_ref().len(), 32);
    }

    #[test]
    fn rfc7636_appendix_b_challenge_decodes() {
        let challenge =
            CodeChallenge::from_base64("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM").unwrap();
        assert_eq!(challenge.0.as_ref().len(), 32);
    }

    #[test]
    fn rfc7636_appendix_b_from_verifier_matches_challenge() {
        let verifier =
            CodeVerifier::from_base64("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap();
        let expected =
            CodeChallenge::from_base64("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM").unwrap();

        let computed = CodeChallenge::from_verifier(&verifier);
        assert_eq!(
            computed, expected,
            "from_verifier должен давать RFC 7636 challenge"
        );
    }

    #[test]
    fn rfc7636_appendix_b_verify_succeeds() {
        let verifier =
            CodeVerifier::from_base64("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap();
        let challenge =
            CodeChallenge::from_base64("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM").unwrap();

        assert!(
            challenge.verify(&verifier),
            "CodeChallenge::verify должен пройти на RFC 7636 test vector"
        );
        assert!(
            CodeChallengeMethod::S256.verify(&verifier, &challenge),
            "CodeChallengeMethod::verify должен пройти на RFC 7636 test vector"
        );
    }

    // ============ PKCE: verify consistency ============

    #[test]
    fn challenge_verify_accepts_matching_verifier() {
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();
        assert!(
            challenge.verify(&verifier),
            "CodeChallenge::verify должен принимать правильную пару"
        );
    }

    #[test]
    fn challenge_verify_rejects_wrong_verifier() {
        let (_, challenge) = CodeChallengeMethod::S256.generate().unwrap();
        let (other_verifier, _) = CodeChallengeMethod::S256.generate().unwrap();
        assert!(!challenge.verify(&other_verifier));
    }

    #[test]
    fn challenge_verify_matches_method_verify() {
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();

        assert_eq!(
            challenge.verify(&verifier),
            CodeChallengeMethod::S256.verify(&verifier, &challenge),
            "CodeChallenge::verify и CodeChallengeMethod::verify должны согласовываться"
        );

        let (other_verifier, _) = CodeChallengeMethod::S256.generate().unwrap();
        assert_eq!(
            challenge.verify(&other_verifier),
            CodeChallengeMethod::S256.verify(&other_verifier, &challenge),
        );
    }

    // ============ PKCE: to_sha256 / from_sha256 / from_verifier ============
    #[test]
    fn to_sha256_is_identity_on_challenge_bytes() {
        let (_, challenge) = CodeChallengeMethod::S256.generate().unwrap();
        let hash = challenge.to_sha256();
        assert_eq!(hash.as_bytes_array(), *challenge.0.as_ref());
    }

    #[test]
    fn from_sha256_to_sha256_roundtrip() {
        let (_, challenge) = CodeChallengeMethod::S256.generate().unwrap();
        let hash = challenge.to_sha256();
        let back = CodeChallenge::from_sha256(hash);
        assert_eq!(back.to_sha256(), hash);
    }

    #[test]
    fn from_verifier_equals_to_challenge() {
        let (verifier, challenge) = CodeChallengeMethod::S256.generate().unwrap();
        assert_eq!(verifier.to_challenge(), challenge);
        assert_eq!(CodeChallenge::from_verifier(&verifier), challenge);
    }

    #[test]
    fn from_sha256_matches_from_impl() {
        let (_, challenge) = CodeChallengeMethod::S256.generate().unwrap();
        let hash = challenge.to_sha256();

        let via_method = CodeChallenge::from_sha256(hash);
        let via_impl = CodeChallenge::from(hash);
        assert_eq!(via_method, via_impl);
    }

    // ============ PKCE: properties ============

    #[test]
    fn generate_produces_different_pairs() {
        let (v1, c1) = CodeChallengeMethod::S256.generate().unwrap();
        let (v2, c2) = CodeChallengeMethod::S256.generate().unwrap();
        assert_ne!(v1, v2);
        assert_ne!(c1, c2);
    }

    #[test]
    fn different_verifiers_produce_different_challenges() {
        let v1 = CodeVerifier::try_rand().unwrap();
        let v2 = CodeVerifier::try_rand().unwrap();
        assert_ne!(v1.to_challenge(), v2.to_challenge());
    }

    #[test]
    fn code_challenge_method_as_str() {
        assert_eq!(CodeChallengeMethod::S256.as_str(), "S256");
    }

    #[test]
    fn b64u_roundtrip_matches_rfc_verifier() {
        let rfc = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let bytes = b64u::decode(rfc).unwrap();
        let reencoded = b64u::encode(&bytes);

        eprintln!("decoded len = {}", bytes.len());
        eprintln!("reencoded  = {reencoded}");
        eprintln!("rfc        = {rfc}");
        eprintln!("len reencoded = {}", reencoded.len());

        assert_eq!(
            reencoded, rfc,
            "b64u::encode должен давать тот же base64url-no-pad"
        );
        assert_eq!(reencoded.len(), 43);
    }
}
