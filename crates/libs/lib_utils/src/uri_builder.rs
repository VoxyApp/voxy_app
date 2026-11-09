use indexmap::IndexMap;
use paste::paste;
use std::borrow::Cow;

macro_rules! generate_with_param {
    ($($param:ident),+ $(,)?) => {
        $(
            paste! {
                /// Adds the `$param` parameter to the URI.
                ///
                /// Accepts anything that converts into `Cow<'a, str>`:
                /// `&str`, `String`, `Cow<'a, str>`, `&String`.
                #[inline(always)]
                pub fn [<add_ $param _str>]<V>(&mut self, value: V)
                where
                    V: Into<Cow<'a, str>>,
                {
                    self.add_param_str(stringify!($param), value);
                }

                /// Returns a new builder with the `$param` parameter added.
                #[inline(always)]
                pub fn [<with_ $param _str>]<V>(mut self, value: V) -> Self
                where
                    V: Into<Cow<'a, str>>,
                {
                    self.add_param_str(stringify!($param), value);
                    self
                }

                /// Adds the `$param` parameter to the URI if the value is `Some`.
                #[inline(always)]
                pub fn [<add_ $param _str_opt>]<V>(&mut self, value: Option<V>)
                where
                    V: Into<Cow<'a, str>>,
                {
                    self.add_param_str_opt(stringify!($param), value);
                }

                /// Returns a new builder with the `$param` parameter added if the value is `Some`.
                #[inline(always)]
                pub fn [<with_ $param _str_opt>]<V>(mut self, value: Option<V>) -> Self
                where
                    V: Into<Cow<'a, str>>,
                {
                    self.add_param_str_opt(stringify!($param), value);
                    self
                }
            }
        )+
    };
}

/// A builder for constructing URIs with query parameters.
///
/// # Example
/// ```rust,no_run
/// use lib_utils::UriBuilder;
///
/// let uri = UriBuilder::new("https://example.com")
///     .with_client_id_str("my-client")
///     .with_redirect_uri_str("https://redirect.com")
///     .build(true);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct UriBuilder<'a> {
    base: Cow<'a, str>,
    path: Cow<'a, str>,
    params: IndexMap<Cow<'a, str>, Cow<'a, str>>,
}

impl<'a> Default for UriBuilder<'a> {
    fn default() -> Self {
        Self {
            base: Cow::Borrowed(""),
            params: IndexMap::new(),
            path: Cow::Borrowed(""),
        }
    }
}

#[allow(unused)]
impl<'a> UriBuilder<'a> {
    /// Creates a new `UriBuilder` with the given base URI.
    #[inline(always)]
    pub fn new(uri: impl Into<Cow<'a, str>>) -> Self {
        Self {
            base: uri.into(),
            path: Cow::Borrowed(""),
            params: IndexMap::new(),
        }
    }

    /// Sets the path.
    #[inline(always)]
    pub fn with_path(mut self, path: impl Into<Cow<'a, str>>) -> Self {
        self.path = path.into();
        self
    }

    /// Sets the base URI.
    #[inline(always)]
    pub fn with_uri(mut self, uri: impl Into<Cow<'a, str>>) -> Self {
        self.base = uri.into();
        self
    }

    // =====================================================================
    // STR — строковые параметры
    // =====================================================================

    /// Adds a string query parameter.
    ///
    /// `value` accepts anything convertible into `Cow<'a, str>`:
    /// `&str`, `String`, `Cow<'a, str>`, `&String`.
    ///
    /// Empty value is silently ignored. Empty key is never produced because
    /// all keys are `&'static str` from the macro.
    #[inline(always)]
    pub fn add_param_str<V>(&mut self, key: &'a str, value: V)
    where
        V: Into<Cow<'a, str>>,
    {
        let value = value.into();

        if value.is_empty() {
            return;
        }

        self.params.insert(Cow::Borrowed(key), value);
    }

    /// Returns a new builder with a string query parameter added.
    #[inline(always)]
    pub fn with_param_str<V>(mut self, key: &'a str, value: V) -> Self
    where
        V: Into<Cow<'a, str>>,
    {
        self.add_param_str(key, value);
        self
    }

    /// Adds a string query parameter if the value is `Some`.
    #[inline(always)]
    pub fn add_param_str_opt<V>(&mut self, key: &'a str, value: Option<V>)
    where
        V: Into<Cow<'a, str>>,
    {
        if let Some(v) = value {
            self.add_param_str(key, v);
        }
    }

    /// Returns a new builder with a string query parameter added if the value is `Some`.
    #[inline(always)]
    pub fn with_param_str_opt<V>(mut self, key: &'a str, value: Option<V>) -> Self
    where
        V: Into<Cow<'a, str>>,
    {
        self.add_param_str_opt(key, value);
        self
    }

    // =====================================================================
    // Build
    // =====================================================================

    /// Builds the final URI as a `String`.
    ///
    /// If `trim_slash` is true, removes a trailing slash from the base URI
    /// before adding parameters.
    #[inline]
    pub fn build(&self, trim_slash: bool) -> String {
        let base = if trim_slash {
            self.base.trim_end_matches('/')
        } else {
            &self.base
        };

        let path = self.path.as_ref();

        let clean_path = path.strip_prefix('/').unwrap_or(path);

        // Calculate total capacity
        let mut capacity = base.len();
        if !clean_path.is_empty() {
            capacity += 1 + clean_path.len(); // '/' + path
        }
        capacity += self.params.len() * 30;

        let mut result = String::with_capacity(capacity);

        result.push_str(base);

        if !clean_path.is_empty() {
            if !result.ends_with('/') {
                result.push('/');
            }
            result.push_str(clean_path);
        }

        if !self.params.is_empty() {
            result.push('?');

            let mut first = true;
            for (key, value) in &self.params {
                if !first {
                    result.push('&');
                }
                first = false;

                self.encode_directly(key, &mut result);
                result.push('=');
                self.encode_directly(value, &mut result);
            }
        }

        result
    }

    /// Пишет закодированный параметр прямо в строку, без промежуточных аллокаций.
    #[inline(always)]
    fn encode_directly(&self, s: &str, output: &mut String) {
        for &b in s.as_bytes() {
            match b {
                // unreserved characters (RFC 3986)
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    output.push(b as char);
                }
                // space -> %20
                b' ' => {
                    output.push('%');
                    output.push('2');
                    output.push('0');
                }
                // everything else -> %XX
                _ => {
                    output.push('%');
                    output.push(Self::hex_char(b >> 4));
                    output.push(Self::hex_char(b & 0x0F));
                }
            }
        }
    }

    #[inline(always)]
    const fn hex_char(n: u8) -> char {
        match n {
            0..=9 => (b'0' + n) as char,
            _ => (b'A' + (n - 10)) as char,
        }
    }

    generate_with_param!(
        response_type,
        client_id,
        redirect_uri,
        scope,
        state,
        code,
        prompt,
        code_challenge,
        code_challenge_method,
        error,
        error_description,
        nonce,
        packed
    );
}

#[cfg(test)]
mod tests {
    use lib_macros::target_test;

    use super::*;

    #[target_test]
    fn test_basic_build() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("/api/oauth2/authorize")
            .with_client_id_str("abc")
            .with_scope_str("openid")
            .build(true);
        assert_eq!(
            uri,
            "https://example.com/api/oauth2/authorize?client_id=abc&scope=openid"
        );
    }

    #[target_test]
    fn test_path_without_slash() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("api/oauth2/authorize")
            .build(true);
        assert_eq!(uri, "https://example.com/api/oauth2/authorize");
    }

    #[target_test]
    fn test_base_with_trailing_slash() {
        let uri = UriBuilder::new("https://example.com/")
            .with_path("/api/oauth2/authorize")
            .build(true);
        assert_eq!(uri, "https://example.com/api/oauth2/authorize");
    }

    #[target_test]
    fn test_base_without_trailing_slash() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("/api/oauth2/authorize")
            .build(false);
        assert_eq!(uri, "https://example.com/api/oauth2/authorize");
    }

    #[target_test]
    fn test_empty_path() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("")
            .with_client_id_str("abc")
            .build(true);
        assert_eq!(uri, "https://example.com?client_id=abc");
    }

    #[target_test]
    fn test_path_with_encoding() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("/api/oauth2/authorize")
            .with_param_str("redirect_uri", "https://example.com/callback?with=params")
            .build(true);
        assert_eq!(
            uri,
            "https://example.com/api/oauth2/authorize?redirect_uri=https%3A%2F%2Fexample.com%2Fcallback%3Fwith%3Dparams"
        );
    }

    #[target_test]
    fn test_path_with_special_chars() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("/api/oauth2/authorize")
            .with_param_str("state", "abc 123!@#")
            .build(true);
        assert_eq!(
            uri,
            "https://example.com/api/oauth2/authorize?state=abc%20123%21%40%23"
        );
    }

    #[target_test]
    fn test_complex_url() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("/api/oauth2/authorize")
            .with_response_type_str("code")
            .with_client_id_str("abc123")
            .with_redirect_uri_str("https://client.com/callback")
            .with_state_str("xyz789")
            .with_code_challenge_str("challenge123")
            .with_code_challenge_method_str("S256")
            .with_prompt_str("login")
            .build(true);

        assert!(uri.starts_with("https://example.com/api/oauth2/authorize?"));
        assert!(uri.contains("response_type=code"));
        assert!(uri.contains("client_id=abc123"));
        assert!(uri.contains("redirect_uri=https%3A%2F%2Fclient.com%2Fcallback"));
        assert!(uri.contains("state=xyz789"));
        assert!(uri.contains("code_challenge=challenge123"));
        assert!(uri.contains("code_challenge_method=S256"));
        assert!(uri.contains("prompt=login"));
    }

    // =====================================================================
    // Cow / Into acceptance tests
    // =====================================================================

    #[target_test]
    fn accepts_borrowed_str() {
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str("abc")
            .build(true);
        assert!(uri.contains("client_id=abc"));
    }

    #[target_test]
    fn accepts_owned_string() {
        let s = String::from("abc");
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str(s)
            .build(true);
        assert!(uri.contains("client_id=abc"));
    }

    #[target_test]
    fn accepts_string_reference() {
        let s = String::from("abc");
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str(&s)
            .build(true);
        assert!(uri.contains("client_id=abc"));
    }

    #[target_test]
    fn accepts_cow_borrowed() {
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str(Cow::<str>::Borrowed("abc"))
            .build(true);
        assert!(uri.contains("client_id=abc"));
    }

    #[target_test]
    fn accepts_cow_owned() {
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str(Cow::<str>::Owned(String::from("abc")))
            .build(true);
        assert!(uri.contains("client_id=abc"));
    }

    #[target_test]
    fn accepts_option_str() {
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str_opt(Some("abc"))
            .build(true);
        assert!(uri.contains("client_id=abc"));
    }

    #[target_test]
    fn accepts_option_string() {
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str_opt(Some(String::from("abc")))
            .build(true);
        assert!(uri.contains("client_id=abc"));
    }

    #[target_test]
    fn accepts_option_none_str() {
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str_opt(None::<&str>)
            .build(true);
        assert_eq!(uri, "https://example.com");
    }

    #[target_test]
    fn accepts_option_none_string() {
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str_opt(None::<String>)
            .build(true);
        assert_eq!(uri, "https://example.com");
    }

    #[target_test]
    fn owned_string_survives_build() {
        // Локальная строка умирает до вызова build,
        // но владение уже передано в builder через Cow::Owned.
        let uri = {
            let s = String::from("abc");
            UriBuilder::new("https://example.com")
                .with_client_id_str(s)
                .build(true)
        };
        assert!(uri.contains("client_id=abc"));
    }

    #[target_test]
    fn empty_value_is_ignored() {
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str("")
            .build(true);
        assert_eq!(uri, "https://example.com");
    }

    #[target_test]
    fn empty_value_opt_is_ignored() {
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str_opt(Some(""))
            .build(true);
        assert_eq!(uri, "https://example.com");
    }

    #[target_test]
    fn last_value_wins_for_same_key() {
        // IndexMap.insert перезаписывает по ключу.
        let uri = UriBuilder::new("https://example.com")
            .with_client_id_str("first")
            .with_client_id_str("second")
            .build(true);
        assert!(uri.contains("client_id=second"));
        assert!(!uri.contains("client_id=first"));
    }
}
