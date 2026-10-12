use std::ops::Deref;

use crate::{
    Error, Result,
    header::{Algorithm, Header, PayloadType},
    payload::{AccessPayload, CsrfPayload, IdPayload, Payload, RefreshPayload, TmpPayload},
    signature::Signature,
};
use bytes::Bytes;
use ed25519_dalek::{Signature as DalekSignature, Verifier, VerifyingKey};

// Константы для позиций в токене - [header][payload][signature]
pub const HEADER_START: usize = 0;
pub const HEADER_END: usize = Header::SIZE;
pub const SIGNATURE_SIZE: usize = Signature::SIZE;

#[derive(Debug, Clone)]
pub struct Token {
    /// Raw token bytes (original)
    pub raw: Bytes,
    /// Header of token (always parsed)
    pub header: Header,
    /// Signature of token (64 bytes)
    pub signature: Signature,
    /// Raw payload data (after header, before signature)
    pub payload: Bytes,
}

impl Token {
    #[cfg(feature = "b64")]
    pub fn to_base64(&self) -> String {
        grapple_utils::b64u::encode(&self.raw)
    }

    #[cfg(feature = "b64")]
    pub fn from_base64(s: &str) -> Result<Self> {
        let bytes = grapple_utils::b64u::decode(s).map_err(|_| Error::InvalidBase64)?;
        Self::from_bytes(Bytes::from(bytes))
    }

    #[cfg(feature = "b64")]
    pub fn from_base64_validate(s: &str, public_key: &[u8; 32]) -> Result<Self> {
        let bytes = grapple_utils::b64u::decode(s).map_err(|_| Error::InvalidBase64)?;
        Self::from_bytes_validate(Bytes::from(bytes), public_key)
    }

    /// Create token from raw bytes with format: [[`header` `payload` `signature`]]
    pub fn from_bytes(bytes: Bytes) -> Result<Self> {
        if bytes.len() < HEADER_END + SIGNATURE_SIZE {
            return Err(Error::InvalidTokenLength);
        }

        let header_bytes = bytes.slice(..Header::SIZE);
        let signature_bytes = bytes.slice(bytes.len() - SIGNATURE_SIZE..);
        let payload = bytes.slice(Header::SIZE..bytes.len() - SIGNATURE_SIZE);

        let Some(header) = Header::from_slice(&header_bytes) else {
            return Err(Error::InvalidHeader);
        };

        let signature = Signature::from_bytes(signature_bytes)?;

        Ok(Self {
            raw: bytes,
            header,
            signature,
            payload,
        })
    }

    /// Create token from raw bytes with validation
    pub fn from_bytes_validate(bytes: Bytes, public_key: &[u8; 32]) -> Result<Self> {
        let token = Self::from_bytes(bytes)?;
        token.verify(public_key)?;
        Ok(token)
    }

    /// Verify signature of token - НОЛЬ АЛЛОКАЦИЙ
    #[inline(always)]
    pub fn verify(&self, public_key: &[u8; 32]) -> Result<()> {
        // Проверяем алгоритм
        if self.header.algorithm != Algorithm::Ed25519 {
            return Err(Error::UnsupportedAlgorithm);
        }

        let signature_start = self.raw.len() - SIGNATURE_SIZE;
        let data_to_sign = &self.raw[HEADER_START..signature_start];

        // VerifyingKey::from_bytes - это просто копирование 32 байт
        let verifying_key = match VerifyingKey::from_bytes(public_key) {
            Ok(key) => key,
            Err(_) => return Err(Error::InvalidKey),
        };

        // DalekSignature::from_bytes - это просто копирование 64 байт
        let signature = DalekSignature::from_bytes(&self.signature.0);

        // verify - чистая математика, без аллокаций
        verifying_key
            .verify(data_to_sign, &signature)
            .map_err(|_| Error::InvalidSignature)?;

        Ok(())
    }

    pub fn verify_parse(&self, public_key: &[u8; 32]) -> Result<Payload> {
        self.verify(public_key)?;

        let payload = self.parse_payload()?;

        payload.validate()?;

        // Validate time
        if !payload.is_valid_now() {
            return Err(Error::TokenExpired);
        }

        Ok(payload)
    }

    /// Parse payload into concrete type
    pub fn parse_payload(&self) -> Result<Payload> {
        if self.payload.is_empty() {
            return Err(Error::EmptyPayload);
        }

        match self.header.payload_type {
            PayloadType::Access => {
                let p: AccessPayload =
                    rmp_serde::from_slice(&self.payload).map_err(|_| Error::InvalidPayload)?;
                Ok(Payload::Access(p))
            }
            PayloadType::Refresh => {
                let p: RefreshPayload =
                    rmp_serde::from_slice(&self.payload).map_err(|_| Error::InvalidPayload)?;
                Ok(Payload::Refresh(p))
            }
            PayloadType::Id => {
                let p: IdPayload =
                    rmp_serde::from_slice(&self.payload).map_err(|_| Error::InvalidPayload)?;
                Ok(Payload::Id(p))
            }
            PayloadType::Csrf => {
                let p: CsrfPayload =
                    rmp_serde::from_slice(&self.payload).map_err(|_| Error::InvalidPayload)?;
                Ok(Payload::Csrf(p))
            }
            PayloadType::Tmp => {
                let p: TmpPayload =
                    rmp_serde::from_slice(&self.payload).map_err(|_| Error::InvalidPayload)?;
                Ok(Payload::Tmp(p))
            }
        }
    }

    /// Get header reference
    pub const fn header(&self) -> &Header {
        &self.header
    }

    /// Get signature reference
    pub const fn signature(&self) -> &Signature {
        &self.signature
    }

    /// Get payload reference
    pub const fn payload(&self) -> &Bytes {
        &self.payload
    }

    /// Get token type
    pub const fn token_type(&self) -> PayloadType {
        self.header.payload_type
    }

    /// Get key ID
    pub const fn key_id(&self) -> lib_protocol::identifiers::KeyId {
        self.header.key_id
    }

    /// Get algorithm
    pub const fn algorithm(&self) -> Algorithm {
        self.header.algorithm
    }

    /// Split token into components
    pub fn into_parts(self) -> (Header, Bytes, Signature) {
        (self.header, self.payload, self.signature)
    }

    /// Total token length
    pub fn len(&self) -> usize {
        self.raw.len()
    }

    /// Check if token is empty
    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    /// Get raw token bytes
    pub fn to_bytes(&self) -> Bytes {
        self.raw.clone()
    }

    #[cfg(feature = "json")]
    pub fn to_json(&self) -> Result<serde_json::Value> {
        let payload = self.parse_payload()?;
        Ok(serde_json::json!({
            "header": {
                "version": self.header.version,
                "type": self.header.payload_type,
                "algorithm": self.header.algorithm,
                "key_id": self.header.key_id.0,
                "flags": self.header.flags,
            },
            "payload": match payload {
                Payload::Access(p) => serde_json::to_value(&p)?,
                Payload::Refresh(p) => serde_json::json!({
                    "exp": p.exp,
                    "user_id": p.user_id,
                    "session_id": p.session_id,
                    "client_id": p.client_id,
                    "tenant_id": p.tenant_id,
                    "jti": p.jti,
                    "secret": "<redacted>"
                }),
                Payload::Id(p) => serde_json::to_value(&p)?,
                Payload::Csrf(p) => serde_json::to_value(&p)?,
                Payload::Tmp(p) => serde_json::to_value(&p)?,
            },
            "signature": hex::encode(self.signature.0),
        }))
    }

    pub fn to_hex(&self) -> String {
        hex::encode(&self.raw)
    }

    pub fn from_hex(s: &str) -> Result<Self> {
        let bytes = hex::decode(s).map_err(|_| Error::InvalidHex)?;
        Self::from_bytes(Bytes::from(bytes))
    }
}

impl AsRef<[u8]> for Token {
    fn as_ref(&self) -> &[u8] {
        &self.raw
    }
}

impl Deref for Token {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.raw
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::{Algorithm, Flags, PayloadType, Version};
    use ed25519_dalek::{Signer, SigningKey};
    use lib_protocol::identifiers::KeyId;
    use serde::Serialize;

    fn create_test_token() -> (Token, [u8; 32], [u8; 32]) {
        // Generate real key pair
        let mut data: [u8; 32] = [0_u8; 32];
        rand::fill(&mut data);

        let signing_key = SigningKey::from_bytes(&data);
        let verifying_key = signing_key.verifying_key();

        let public_key = verifying_key.to_bytes();
        let private_key = signing_key.to_bytes();

        // Create header
        let header = Header {
            version: Version::V1,
            payload_type: PayloadType::Access,
            algorithm: Algorithm::Ed25519,
            key_id: KeyId(1),
            flags: Flags::none(),
        };

        // Create payload
        #[derive(Serialize)]
        struct TestPayload {
            user_id: u64,
            permissions: u32,
        }

        let payload = TestPayload {
            user_id: 12345,
            permissions: 0b1010,
        };

        let payload_bytes = rmp_serde::to_vec(&payload).unwrap();

        // Sign (header + payload) - ВАЖНО: подписываем header + payload
        let mut data_to_sign = Vec::new();
        data_to_sign.extend_from_slice(&header.as_bytes());
        data_to_sign.extend_from_slice(&payload_bytes);

        let signature_bytes = signing_key.sign(&data_to_sign).to_bytes();
        let signature = Signature::from_slice(&signature_bytes).unwrap();

        // Build token: [header][payload][signature]
        let mut token_bytes = Vec::new();
        token_bytes.extend_from_slice(&header.as_bytes());
        token_bytes.extend_from_slice(&payload_bytes);
        token_bytes.extend_from_slice(&signature.as_bytes());

        let token = Token::from_bytes(Bytes::from(token_bytes)).unwrap();

        (token, public_key, private_key)
    }

    #[test]
    fn test_constants() {
        assert_eq!(HEADER_START, 0);
        assert_eq!(HEADER_END, Header::SIZE);
        assert_eq!(HEADER_END, 5);
    }

    #[test]
    fn test_token_from_bytes_valid() {
        let (token, public_key, _) = create_test_token();

        assert_eq!(token.header().version as u8, 1);
        assert_eq!(token.header().payload_type as u8, 1);
        assert_eq!(token.header().key_id.0, 1);
        assert_eq!(token.token_type(), PayloadType::Access);

        assert!(token.verify(&public_key).is_ok());
        assert_eq!(token.len(), token.raw.len());
    }

    #[test]
    fn test_token_from_bytes_too_short() {
        let bytes = Bytes::from(vec![1, 2, 3, 4]);
        let result = Token::from_bytes(bytes);
        assert!(matches!(result, Err(Error::InvalidTokenLength)));
    }

    #[test]
    fn test_token_verify_valid() {
        let (token, public_key, _) = create_test_token();
        assert!(token.verify(&public_key).is_ok());
    }

    #[test]
    fn test_token_verify_invalid_key() {
        let (token, _, _) = create_test_token();
        let wrong_key = [0u8; 32];
        assert!(token.verify(&wrong_key).is_err());
    }

    #[test]
    fn test_token_verify_tampered_payload() {
        let (token, public_key, _) = create_test_token();

        // Tamper payload
        unsafe {
            let ptr = token.payload.as_ptr() as *mut u8;
            *ptr = ptr.read().wrapping_add(1);
        }

        assert!(token.verify(&public_key).is_err());
    }

    #[test]
    fn test_token_from_bytes_validate() {
        let (token, public_key, _) = create_test_token();
        let bytes = token.to_bytes();

        let validated = Token::from_bytes_validate(bytes, &public_key).unwrap();
        assert_eq!(validated.header().version as u8, 1);
    }

    #[test]
    fn test_token_from_bytes_validate_invalid() {
        let (token, public_key, _) = create_test_token();
        let mut bytes_vec = token.to_bytes().to_vec();

        // Tamper
        if !bytes_vec.is_empty() {
            bytes_vec[10] = bytes_vec[10].wrapping_add(1);
        }

        let result = Token::from_bytes_validate(Bytes::from(bytes_vec), &public_key);
        assert!(result.is_err());
    }

    #[test]
    fn test_token_into_parts() {
        let (token, _, _) = create_test_token();
        let header = *token.header();
        let payload = token.payload().clone();
        let signature = *token.signature();

        let (h, p, s) = token.into_parts();
        assert_eq!(h.version, header.version);
        assert_eq!(p, payload);
        assert_eq!(s.0, signature.0);
    }

    #[test]
    fn test_token_to_bytes() {
        let (original, public_key, _) = create_test_token();
        let bytes = original.to_bytes();
        let recovered = Token::from_bytes(bytes).unwrap();

        assert!(recovered.verify(&public_key).is_ok());
        assert_eq!(recovered.header().version, original.header().version);
        assert_eq!(recovered.payload().len(), original.payload().len());
    }

    #[test]
    fn test_token_as_ref() {
        let (token, _, _) = create_test_token();
        let bytes_ref = token.as_ref();
        assert_eq!(bytes_ref.len(), token.len());
    }
}
