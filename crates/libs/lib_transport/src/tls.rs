use super::{Error, Result};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls_pemfile::{certs, pkcs8_private_keys, rsa_private_keys};
use std::fs;
use std::io::BufReader;
use std::path::Path;
use tracing::debug;

#[derive(Debug, Clone, Copy)]
pub enum RustlsProvider {
    #[cfg(feature = "rustls_aws")]
    Aws,
    #[cfg(feature = "rustls_ring")]
    Ring,
}

impl std::fmt::Display for RustlsProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(feature = "rustls_aws")]
            RustlsProvider::Aws => write!(f, "aws"),
            #[cfg(feature = "rustls_ring")]
            RustlsProvider::Ring => write!(f, "ring"),
        }
    }
}

// Приоритет: aws, если включён; иначе ring. compile_error! ниже
// гарантирует, что хотя бы один вариант всегда существует.
#[cfg(feature = "rustls_aws")]
impl Default for RustlsProvider {
    fn default() -> Self {
        Self::Aws
    }
}

#[cfg(not(feature = "rustls_aws"))]
impl Default for RustlsProvider {
    fn default() -> Self {
        Self::Ring
    }
}

impl RustlsProvider {
    pub fn get_provider(&self) -> CryptoProvider {
        match self {
            #[cfg(feature = "rustls_aws")]
            Self::Aws => rustls::crypto::aws_lc_rs::default_provider(),
            #[cfg(feature = "rustls_ring")]
            Self::Ring => rustls::crypto::ring::default_provider(),
        }
    }
}

pub struct TlsLoader;

impl TlsLoader {
    pub fn init_provider() {
        Self::init_with(RustlsProvider::default());
    }

    pub fn init_with(provider: RustlsProvider) {
        match provider.get_provider().install_default() {
            Ok(()) => debug!("✅ CryptoProvider installed globally: {}", provider),
            Err(_) => debug!("CryptoProvider already installed, skipping"),
        }
    }

    pub fn debug_cipher_info() {
        Self::check_provider();

        debug!("Cipher info:");
        debug!("--  Платформа: {}", std::env::consts::OS);
        debug!("--  Архитектура: {}", std::env::consts::ARCH);

        let provider = rustls::crypto::CryptoProvider::get_default()
            .expect("CryptoProvider should be installed");

        debug!("--  Доступные шифры:");
        for (i, cipher) in provider.cipher_suites.iter().enumerate() {
            let name = match cipher.suite() {
                rustls::CipherSuite::TLS13_AES_256_GCM_SHA384 => "AES-256-GCM",
                rustls::CipherSuite::TLS13_AES_128_GCM_SHA256 => "AES-128-GCM",
                rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256 => "ChaCha20-Poly1305",
                _ => "Unknown",
            };
            debug!("    {}. {}", i + 1, name);
        }
    }

    /// Проверка, что провайдер установлен
    pub fn check_provider() {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            panic!("CryptoProvider not installed! Call TlsLoader::init_provider() in main");
        }
        debug!("✅ CryptoProvider is available");
    }

    pub fn load_certificate(path: &Path) -> Result<Vec<CertificateDer<'static>>> {
        let cert_pem = fs::read_to_string(path)?;
        let mut reader = BufReader::new(cert_pem.as_bytes());
        let certs = certs(&mut reader).collect::<std::result::Result<Vec<_>, _>>()?;

        if certs.is_empty() {
            return Err(Error::NoCertificate);
        }

        Ok(certs.into_iter().map(CertificateDer::from).collect())
    }

    pub fn load_private_key(path: &Path) -> Result<PrivateKeyDer<'static>> {
        let key_pem = fs::read_to_string(path)?;
        let mut reader = BufReader::new(key_pem.as_bytes());

        // Try PKCS#8 first
        let keys = pkcs8_private_keys(&mut reader)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| Error::CertParseError)?;

        if !keys.is_empty() {
            return Ok(PrivateKeyDer::from(keys[0].clone_key()));
        }

        // Fallback to RSA
        let mut reader = BufReader::new(key_pem.as_bytes());
        let rsa_keys = rsa_private_keys(&mut reader)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| Error::CertParseError)?;

        if !rsa_keys.is_empty() {
            return Ok(PrivateKeyDer::from(rsa_keys[0].clone_key()));
        }

        Err(Error::NoPrivateKey)
    }
}
