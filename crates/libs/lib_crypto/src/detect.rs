//! Runtime CPU feature detection.

/// True if the CPU supports AES-NI (hardware AES acceleration).
#[cfg(target_arch = "x86_64")]
pub fn has_aes_ni() -> bool {
    std::is_x86_feature_detected!("aes")
}

#[cfg(target_arch = "aarch64")]
pub fn has_aes_ni() -> bool {
    // Apple Silicon and modern ARM servers have AES instructions,
    // but detecting at runtime in stable Rust on aarch64 is awkward.
    // Conservative default: ChaCha.
    false
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub fn has_aes_ni() -> bool {
    false
}
