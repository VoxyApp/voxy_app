pub mod file;
mod uri_builder;

use rand::{Rng, RngExt};
pub use uri_builder::UriBuilder;

pub fn generate_random_string(len: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";

    if len == 0 {
        return String::new();
    }

    let mut rng = rand::rng();
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        out.push(CHARS[rng.random_range(0..CHARS.len())] as char);
    }
    out
}
