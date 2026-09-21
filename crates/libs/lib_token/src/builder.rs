use crate::{
    header::{Algorithm, Header, Version},
    payload::PayloadTrait,
    signature::Signature,
    token::Token,
};
use crate::{Error, Result};
use bytes::BytesMut;
use ed25519_dalek::{Signer, SigningKey};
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
                flags: 0,
            },
            payload,
            signing_key: None,
        }
    }

    pub fn with_key_id(mut self, key_id: KeyId) -> Self {
        self.header.key_id = key_id;
        self
    }

    pub fn with_flags(mut self, flags: u8) -> Self {
        self.header.flags = flags;
        self
    }

    pub fn sign_with(mut self, signing_key: SigningKey) -> Self {
        self.signing_key = Some(signing_key);
        self
    }

    pub fn build(self) -> Result<Token> {
        let signing_key = self.signing_key.ok_or(Error::SigningKeyRequired)?;

        let payload_bytes = self.payload.to_bytes()?;

        let mut data_to_sign = Vec::with_capacity(Header::SIZE + payload_bytes.len());
        data_to_sign.extend_from_slice(&self.header.as_bytes());
        data_to_sign.extend_from_slice(&payload_bytes);

        let signature = signing_key.sign(&data_to_sign);

        let mut token_bytes =
            BytesMut::with_capacity(Header::SIZE + payload_bytes.len() + Signature::SIZE);
        token_bytes.extend_from_slice(&self.header.as_bytes());
        token_bytes.extend_from_slice(&payload_bytes);
        token_bytes.extend_from_slice(&signature.to_bytes());

        Token::from_bytes(token_bytes.freeze())
    }
}
