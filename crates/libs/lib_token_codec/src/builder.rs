// ./src/builder.rs
use crate::{Error, Result};
use crate::{
    header::{Algorithm, Flags, Header, Version},
    payload::PayloadTrait,
    signature::Signature,
    token::Token,
};
use bytes::BytesMut;
use ed25519_dalek::{Signer, SigningKey};
use lib_codec::{Codec, encode_into};
use lib_protocol::identifiers::KeyId;

pub struct TokenBuilder<T: PayloadTrait> {
    header: Header,
    payload: T,
    signing_key: Option<SigningKey>,
}

impl<T: PayloadTrait> TokenBuilder<T> {
    pub fn new(payload: T) -> Self {
        Self {
            header: Header {
                version: Version::V1,
                payload_type: T::payload_type(),
                algorithm: Algorithm::Ed25519,
                key_id: KeyId(0),
                flags: Flags::none(),
            },
            payload,
            signing_key: None,
        }
    }

    #[inline]
    pub fn with_key_id(mut self, key_id: KeyId) -> Self {
        self.header.key_id = key_id;
        self
    }

    #[inline]
    pub fn with_flags(mut self, flags: Flags) -> Self {
        self.header.flags = flags;
        self
    }

    #[inline]
    pub fn sign_with(mut self, signing_key: SigningKey) -> Self {
        self.signing_key = Some(signing_key);
        self
    }

    #[inline]
    pub fn sign_with_ref(self, signing_key: &SigningKey) -> Self {
        self.sign_with(signing_key.clone())
    }

    pub fn build(self) -> Result<Token> {
        let signing_key = self.signing_key.ok_or(Error::SigningKeyRequired)?;

        let mut token_bytes = BytesMut::with_capacity(Header::SIZE + 256 + Signature::SIZE);

        token_bytes.extend_from_slice(&self.header.to_bytes());
        lib_codec::encode_into(&self.payload, &mut token_bytes)
            .map_err(|_| Error::SerializePayload)?;

        let signature = signing_key.sign(&token_bytes);
        token_bytes.extend_from_slice(&signature.to_bytes());

        Token::from_bytes(token_bytes.freeze())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attributes, payload::AccessPayload};
    use lib_protocol::{
        PermMask,
        identifiers::{ClientId, IdUuid, SessionId},
    };

    fn payload() -> AccessPayload {
        AccessPayload::now(
            300,
            None,
            SessionId::now_v7(),
            ClientId::now_v7(),
            PermMask::none(),
            Attributes::default(),
        )
    }

    fn signing_key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    #[test]
    fn build_without_signing_key_fails() {
        let err = TokenBuilder::new(payload()).build().unwrap_err();
        assert!(matches!(err, Error::SigningKeyRequired));
    }

    #[test]
    fn build_produces_correct_length() {
        let payload_bytes = payload().to_bytes().unwrap().to_vec();
        let expected_len = Header::SIZE + payload_bytes.len() + Signature::SIZE;

        let token = TokenBuilder::new(payload())
            .with_key_id(KeyId(1))
            .with_flags(Flags::none())
            .sign_with(signing_key())
            .build()
            .unwrap();

        assert_eq!(token.len(), expected_len);
    }

    #[test]
    fn build_sets_header_fields() {
        let token = TokenBuilder::new(payload())
            .with_key_id(KeyId(42))
            .with_flags(Flags::none())
            .sign_with(signing_key())
            .build()
            .unwrap();

        assert_eq!(token.header().version, Version::V1);
        assert_eq!(token.header().algorithm, Algorithm::Ed25519);
        assert_eq!(token.header().key_id.0, 42);
        assert_eq!(token.token_type(), crate::header::PayloadType::Access);
    }

    #[test]
    fn build_signature_verifies() {
        use ed25519_dalek::Verifier;

        let sk = signing_key();
        let vk = sk.verifying_key();

        let token = TokenBuilder::new(payload()).sign_with(sk).build().unwrap();

        let bytes = token.as_ref();
        let (msg, sig_bytes) = bytes.split_at(bytes.len() - Signature::SIZE);
        let sig = ed25519_dalek::Signature::from_slice(sig_bytes).unwrap();

        vk.verify(msg, &sig).unwrap();
    }

    #[test]
    fn sign_with_ref_produces_valid_token() {
        let sk = signing_key();

        let t1 = TokenBuilder::new(payload())
            .sign_with(sk.clone())
            .build()
            .unwrap();

        let t2 = TokenBuilder::new(payload())
            .sign_with_ref(&sk)
            .build()
            .unwrap();

        assert_eq!(t1.len(), t2.len());
    }
}
