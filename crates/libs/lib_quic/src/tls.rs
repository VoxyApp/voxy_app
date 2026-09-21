use super::{Error, Result};
use quinn::rustls;
use quinn::rustls::crypto::{aws_lc_rs, CryptoProvider};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::ServerConfig as TlsServerConfig;
use rustls_pemfile::{certs, pkcs8_private_keys, rsa_private_keys};
use std::fs;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use tracing::debug;

pub struct TlsLoader;

impl TlsLoader {
    /// Инициализация глобального провайдера (вызвать в main!)
    pub fn init_provider() {
        // Устанавливаем глобальный провайдер
        aws_lc_rs::default_provider()
            .install_default()
            .expect("Failed to install default crypto provider");
        debug!("✅ CryptoProvider installed globally");
    }

    /// Проверка, что провайдер установлен
    pub fn check_provider() {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            panic!("CryptoProvider not installed! Call TlsLoader::init_provider() in main");
        }
        debug!("✅ CryptoProvider is available");
    }

    pub fn debug_cipher_info() {
        // Убеждаемся, что провайдер есть
        Self::check_provider();

        debug!("Cipher info:");
        debug!("--  Платформа: {}", std::env::consts::OS);
        debug!("--  Архитектура: {}", std::env::consts::ARCH);

        // Получаем глобальный провайдер
        let provider = rustls::crypto::CryptoProvider::get_default()
            .expect("CryptoProvider should be installed");

        let cipher_suites = Self::get_platform_cipher_suites(provider);

        debug!("--  Приоритет шифров:");
        for (i, cipher) in cipher_suites.iter().enumerate() {
            let name = match cipher.suite() {
                rustls::CipherSuite::TLS13_AES_256_GCM_SHA384 => "AES-256-GCM",
                rustls::CipherSuite::TLS13_AES_128_GCM_SHA256 => "AES-128-GCM",
                rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256 => "ChaCha20-Poly1305",
                _ => "Unknown",
            };
            debug!("    {}. {}", i + 1, name);
        }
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

    pub fn build_server_config(
        cert_chain: Vec<CertificateDer<'static>>,
        key: PrivateKeyDer<'static>,
    ) -> Result<Arc<quinn::crypto::rustls::QuicServerConfig>> {
        // Проверяем, что провайдер установлен
        Self::check_provider();

        let tls_config = TlsServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(cert_chain, key)?;

        Ok(Arc::new(
            quinn::crypto::rustls::QuicServerConfig::try_from(tls_config)
                .map_err(|_| Error::NoInitialCipherSuite)?,
        ))
    }

    /// Создает клиентскую конфигурацию с оптимальным порядком шифров для текущей платформы
    pub fn build_client_config(
        cert_der: Vec<CertificateDer<'static>>,
    ) -> Result<Arc<quinn::crypto::rustls::QuicClientConfig>> {
        // Проверяем, что провайдер установлен
        Self::check_provider();

        // Получаем глобальный провайдер
        let global_provider = rustls::crypto::CryptoProvider::get_default()
            .expect("CryptoProvider should be installed");

        // Создаем кастомный провайдер с нашим порядком шифров
        let custom_provider = Arc::new(Self::create_platform_provider(global_provider));

        let mut root_store = rustls::RootCertStore::empty();
        for cert in cert_der {
            root_store.add(cert)?;
        }

        // Строим конфигурацию с нашим кастомным провайдером
        let tls_config = rustls::ClientConfig::builder_with_provider(custom_provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| Error::NoInitialCipherSuite)?
            .with_root_certificates(root_store)
            .with_no_client_auth();

        Ok(Arc::new(
            quinn::crypto::rustls::QuicClientConfig::try_from(tls_config)
                .map_err(|_| Error::NoInitialCipherSuite)?,
        ))
    }

    /// Создает провайдер с оптимальным порядком шифров для платформы
    fn create_platform_provider(base_provider: &CryptoProvider) -> CryptoProvider {
        // Определяем платформу и создаем соответствующий порядок шифров
        let cipher_suites = Self::get_platform_cipher_suites(base_provider);

        // Создаем новый провайдер с кастомным списком шифров
        CryptoProvider {
            cipher_suites: cipher_suites.into(),
            ..base_provider.clone()
        }
    }

    /// Определяет оптимальный порядок шифров для текущей платформы
    fn get_platform_cipher_suites(
        base_provider: &CryptoProvider,
    ) -> Vec<rustls::SupportedCipherSuite> {
        // Находим нужные шифры в списке поддерживаемых
        let chacha20 = base_provider
            .cipher_suites
            .iter()
            .find(|cs| cs.suite() == rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256)
            .copied();

        let aes256 = base_provider
            .cipher_suites
            .iter()
            .find(|cs| cs.suite() == rustls::CipherSuite::TLS13_AES_256_GCM_SHA384)
            .copied();

        let aes128 = base_provider
            .cipher_suites
            .iter()
            .find(|cs| cs.suite() == rustls::CipherSuite::TLS13_AES_128_GCM_SHA256)
            .copied();

        // Определяем платформу и выставляем приоритеты
        match std::env::consts::OS {
            "macos" => {
                // macOS: ChaCha20 первый, AES второй
                vec![
                    chacha20.expect("ChaCha20 должен быть доступен"),
                    aes256.expect("AES-256 должен быть доступен"),
                    aes128.expect("AES-128 должен быть доступен"),
                ]
            }
            "ios" => {
                // iOS: ChaCha20 первый
                vec![
                    chacha20.expect("ChaCha20 должен быть доступен"),
                    aes256.expect("AES-256 должен быть доступен"),
                    aes128.expect("AES-128 должен быть доступен"),
                ]
            }
            "android" => {
                // Android: ChaCha20 первый
                vec![
                    chacha20.expect("ChaCha20 должен быть доступен"),
                    aes256.expect("AES-256 должен быть доступен"),
                    aes128.expect("AES-128 должен быть доступен"),
                ]
            }
            "windows" => {
                // Windows: проверяем, современный ли это Windows
                if Self::is_modern_windows() {
                    // Современный Windows: AES первый
                    vec![
                        aes256.expect("AES-256 должен быть доступен"),
                        chacha20.expect("ChaCha20 должен быть доступен"),
                        aes128.expect("AES-128 должен быть доступен"),
                    ]
                } else {
                    // Старый Windows: ChaCha20 первый
                    vec![
                        chacha20.expect("ChaCha20 должен быть доступен"),
                        aes256.expect("AES-256 должен быть доступен"),
                        aes128.expect("AES-128 должен быть доступен"),
                    ]
                }
            }
            _ => {
                // Linux и остальные: оставляем дефолтный порядок (AES первый)
                vec![
                    aes256.expect("AES-256 должен быть доступен"),
                    chacha20.expect("ChaCha20 должен быть доступен"),
                    aes128.expect("AES-128 должен быть доступен"),
                ]
            }
        }
    }

    /// Определяет, является ли Windows современным (с поддержкой VAES)
    fn is_modern_windows() -> bool {
        #[cfg(target_os = "windows")]
        {
            // Пробуем определить через переменные окружения
            std::env::var("PROCESSOR_IDENTIFIER")
                .map(|id| {
                    id.contains("11th")
                        || id.contains("12th")
                        || id.contains("13th")
                        || id.contains("Ryzen 5 5")
                        || id.contains("Ryzen 7 5")
                        || id.contains("Ryzen 9 5")
                })
                .unwrap_or(false)
        }

        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }
}
