use rand::RngExt;

use crate::random::RandomParams;

#[derive(Debug, Clone, Copy)]
pub struct RandomStringParams<'a> {
    len: usize,
    chars: &'a [u8],
}

impl RandomStringParams<'static> {
    /// RFC 3986 unreserved: A-Z a-z 0-9 - . _ ~
    pub const fn oauth2(len: usize) -> Self {
        Self {
            len,
            chars: b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~",
        }
    }
}

impl<'a> RandomStringParams<'a> {
    pub const fn custom(len: usize, chars: &'a [u8]) -> Self {
        Self { len, chars }
    }

    pub fn generate(self) -> String {
        random_string_impl(self.len, self.chars)
    }
}

impl RandomParams for String {
    type Params = RandomStringParams<'static>;

    fn rand(params: RandomStringParams) -> Self {
        random_string_impl(params.len, params.chars)
    }
}

fn random_string_impl(len: usize, chars: &[u8]) -> String {
    let chars_len = chars.len();
    let mut rng = rand::rng();
    let mut out = String::with_capacity(len);

    for _ in 0..len {
        out.push(chars[rng.random_range(0..chars_len)] as char);
    }

    out
}

#[test]
fn test_random_string_length() {
    for len in [0, 1, 16, 32, 66, 100, 1000] {
        let s = RandomStringParams::oauth2(len).generate();

        assert_eq!(s.len(), len, "wrong length for len={}", len);
        assert!(s.chars().all(|c| {
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~".contains(c)
        }));
    }
}
