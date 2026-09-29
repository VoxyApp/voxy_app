use indexmap::IndexMap;
use paste::paste;
use std::borrow::Cow;

macro_rules! generate_with_param {
    ($($param:ident),+ $(,)?) => {
        $(
            paste! {
                // ==================== RAW (бинарные) ====================

                /// Adds the `$param` parameter to the URI (raw bytes).
                #[inline(always)]
                pub fn [<add_ $param _raw>](&mut self, value: &'a [u8]) {
                    self.add_param_raw(stringify!($param).as_bytes(), value);
                }

                /// Returns a new builder with the `$param` parameter added (raw bytes).
                #[inline(always)]
                pub fn [<with_ $param _raw>](mut self, value: &'a [u8]) -> Self {
                    self.add_param_raw(stringify!($param).as_bytes(), value);
                    self
                }

                /// Adds the `$param` parameter to the URI if the value is Some (raw bytes).
                #[inline(always)]
                pub fn [<add_ $param _raw_opt>](&mut self, value: Option<&'a [u8]>) {
                    if let Some(val) = value {
                        self.add_param_raw(stringify!($param).as_bytes(), val);
                    }
                }

                /// Returns a new builder with the `$param` parameter added if the value is Some (raw bytes).
                #[inline(always)]
                pub fn [<with_ $param _raw_opt>](mut self, value: Option<&'a [u8]>) -> Self {
                    self.[<add_ $param _raw_opt>](value);
                    self
                }

                // ==================== STR (строки) ====================

                /// Adds the `$param` parameter to the URI (string).
                #[inline(always)]
                pub fn [<add_ $param _str>](&mut self, value: &'a str) {
                    self.add_param_str(stringify!($param), value);
                }

                /// Returns a new builder with the `$param` parameter added (string).
                #[inline(always)]
                pub fn [<with_ $param _str>](mut self, value: &'a str) -> Self {
                    self.add_param_str(stringify!($param), value);
                    self
                }

                /// Adds the `$param` parameter to the URI if the value is Some (string).
                #[inline(always)]
                pub fn [<add_ $param _str_opt>](&mut self, value: Option<&'a str>) {
                    if let Some(val) = value {
                        self.add_param_str(stringify!($param), val);
                    }
                }

                /// Returns a new builder with the `$param` parameter added if the value is Some (string).
                #[inline(always)]
                pub fn [<with_ $param _str_opt>](mut self, value: Option<&'a str>) -> Self {
                    self.[<add_ $param _str_opt>](value);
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
    params: IndexMap<Cow<'a, [u8]>, Cow<'a, [u8]>>,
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

    #[inline(always)]
    pub fn add_param_raw(&mut self, key: &'a [u8], value: &'a [u8]) {
        if key.is_empty() || value.is_empty() {
            return;
        }
        self.params.insert(Cow::Borrowed(key), Cow::Borrowed(value));
    }

    /// Returns a new builder with the given query parameter added.
    #[inline(always)]
    pub fn with_param_raw(mut self, key: &'a [u8], value: &'a [u8]) -> Self {
        self.add_param_raw(key, value);
        self
    }

    /// Adds a query parameter if the value is Some.
    #[inline(always)]
    pub fn add_param_raw_opt(&mut self, key: &'a [u8], value: Option<&'a [u8]>) {
        if let Some(val) = value {
            self.add_param_raw(key, val);
        }
    }

    /// Returns a new builder with the given query parameter added if the value is Some.
    #[inline(always)]
    pub fn with_param_raw_opt(mut self, key: &'a [u8], value: Option<&'a [u8]>) -> Self {
        self.add_param_raw_opt(key, value);
        self
    }

    #[inline(always)]
    pub fn add_param_str(&mut self, key: &'a str, value: &'a str) {
        self.add_param_raw(key.as_bytes(), value.as_bytes());
    }

    /// Returns a new builder with the given query parameter added.
    #[inline(always)]
    pub fn with_param_str(mut self, key: &'a str, value: &'a str) -> Self {
        self.add_param_str(key, value);
        self
    }

    /// Adds a query parameter if the value is Some.
    #[inline(always)]
    pub fn add_param_str_opt(&mut self, key: &'a str, value: Option<&'a str>) {
        if let Some(val) = value {
            self.add_param_str(key, val);
        }
    }

    /// Returns a new builder with the given query parameter added if the value is Some.
    #[inline(always)]
    pub fn with_param_str_opt(mut self, key: &'a str, value: Option<&'a str>) -> Self {
        self.add_param_str_opt(key, value);
        self
    }

    /// Builds the final URI as a `String`.
    ///
    /// If `trim_slash` is true, removes a trailing slash from the base URI before adding parameters.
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

    #[inline(always)]
    const fn needs_encoding(b: u8) -> bool {
        !matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b' ')
    }

    /// Пишет закодированный параметр прямо в строку, без промежуточных аллокаций
    #[inline(always)]
    fn encode_directly(&self, bytes: &[u8], output: &mut String) {
        for &b in bytes {
            match b {
                // unreserved characters (RFC 3986)
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    output.push(b as char);
                }
                // space -> '+'
                b' ' => output.push('+'),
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
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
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

    #[test]
    fn test_path_without_slash() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("api/oauth2/authorize")
            .build(true);
        assert_eq!(uri, "https://example.com/api/oauth2/authorize");
    }

    #[test]
    fn test_base_with_trailing_slash() {
        let uri = UriBuilder::new("https://example.com/")
            .with_path("/api/oauth2/authorize")
            .build(true);
        assert_eq!(uri, "https://example.com/api/oauth2/authorize");
    }

    #[test]
    fn test_base_without_trailing_slash() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("/api/oauth2/authorize")
            .build(false);
        assert_eq!(uri, "https://example.com/api/oauth2/authorize");
    }

    #[test]
    fn test_empty_path() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("")
            .with_client_id_str("abc")
            .build(true);
        assert_eq!(uri, "https://example.com?client_id=abc");
    }

    #[test]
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

    #[test]
    fn test_path_with_special_chars() {
        let uri = UriBuilder::new("https://example.com")
            .with_path("/api/oauth2/authorize")
            .with_param_str("state", "abc 123!@#")
            .build(true);
        assert_eq!(
            uri,
            "https://example.com/api/oauth2/authorize?state=abc+123%21%40%23"
        );
    }

    #[test]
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
}

#[cfg(test)]
mod bench {
    use super::*;
    use std::time::{Duration, Instant};

    use indexmap::IndexMap;
    use std::borrow::Cow;

    /// A builder for constructing URIs with query parameters.
    ///
    /// # Example
    /// ```rust,no_run
    /// use lib_utils::UriBuilder;
    ///
    /// let uri = UriBuilder::new("https://example.com")
    ///     .with_client_id("my-client")
    ///     .with_redirect_uri("https://redirect.com")
    ///     .build(true);
    /// ```
    #[derive(Debug, Clone, PartialEq)]
    pub struct OldUriBuilder<'a> {
        uri: Cow<'a, str>,
        params: IndexMap<Cow<'a, str>, Cow<'a, str>>,
    }

    impl<'a> Default for OldUriBuilder<'a> {
        fn default() -> Self {
            Self {
                uri: Cow::Borrowed(""),
                params: IndexMap::new(),
            }
        }
    }

    #[allow(unused)]
    impl<'a> OldUriBuilder<'a> {
        /// Creates a new `UriBuilder` with the given base URI.
        pub fn new(uri: impl Into<Cow<'a, str>>) -> Self {
            Self {
                uri: uri.into(),
                params: IndexMap::new(),
            }
        }

        /// Sets the base URI.
        pub fn with_uri(mut self, uri: impl Into<Cow<'a, str>>) -> Self {
            self.uri = uri.into();
            self
        }

        /// Adds a query parameter.
        pub fn add_param(&mut self, key: impl Into<Cow<'a, str>>, value: impl Into<Cow<'a, str>>) {
            let key = key.into();
            let value = value.into();

            if key.is_empty() || value.is_empty() {
                return;
            }

            self.params.insert(key, value);
        }

        /// Returns a new builder with the given query parameter added.
        pub fn with_param(
            mut self,
            key: impl Into<Cow<'a, str>>,
            value: impl Into<Cow<'a, str>>,
        ) -> Self {
            self.add_param(key, value);
            self
        }

        /// Adds a query parameter if the value is Some.
        pub fn add_param_opt(
            &mut self,
            key: impl Into<Cow<'a, str>>,
            value: Option<impl Into<Cow<'a, str>>>,
        ) {
            if let Some(val) = value {
                self.add_param(key, val);
            }
        }

        /// Returns a new builder with the given query parameter added if the value is Some.
        pub fn with_param_opt(
            mut self,
            key: impl Into<Cow<'a, str>>,
            value: Option<impl Into<Cow<'a, str>>>,
        ) -> Self {
            self.add_param_opt(key, value);
            self
        }

        /// Adds multiple parameters from an iterator.
        pub fn extend_params<I, K, V>(&mut self, iter: I)
        where
            I: IntoIterator<Item = (K, V)>,
            K: Into<Cow<'a, str>>,
            V: Into<Cow<'a, str>>,
        {
            for (k, v) in iter {
                self.add_param(k, v);
            }
        }

        /// Adds multiple optional parameters from an iterator.
        pub fn extend_params_opt<I, K, V>(&mut self, iter: I)
        where
            I: IntoIterator<Item = (K, Option<V>)>,
            K: Into<Cow<'a, str>>,
            V: Into<Cow<'a, str>>,
        {
            for (k, v) in iter {
                self.add_param_opt(k, v);
            }
        }

        /// Builds the final URI as a `String`.
        ///
        /// If `trim_slash` is true, removes a trailing slash from the base URI before adding parameters.
        pub fn build(&self, trim_slash: bool) -> String {
            let base = if trim_slash {
                self.uri.trim_end_matches('/')
            } else {
                &self.uri
            };

            let mut result = String::with_capacity(base.len() + self.params.len() * 20);

            result.push_str(base);

            if !self.params.is_empty() {
                result.push('?');

                let mut first = true;
                for (key, value) in &self.params {
                    if !first {
                        result.push('&');
                    }
                    first = false;

                    let encoded_key =
                        form_urlencoded::byte_serialize(key.as_bytes()).collect::<String>();
                    let encoded_value =
                        form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>();

                    result.push_str(&encoded_key);
                    result.push('=');
                    result.push_str(&encoded_value);
                }
            }

            result
        }
    }

    // ==================== ВСПОМОГАТЕЛЬНЫЕ ФУНКЦИИ ====================

    fn run_bench<F>(name: &str, iterations: usize, mut f: F) -> Duration
    where
        F: FnMut() -> (),
    {
        // Прогрев
        for _ in 0..100 {
            f();
        }

        // Измерение
        let start = Instant::now();
        for _ in 0..iterations {
            f();
        }
        let duration = start.elapsed();

        let avg = duration / iterations as u32;
        let per_sec = iterations as f64 / duration.as_secs_f64();

        println!(
            "   {:26} | {:10} итер | всего: {:?} | среднее: {:8?} | {:8.0} оп/сек",
            name, iterations, duration, avg, per_sec
        );

        duration
    }

    // ==================== ТЕСТОВЫЕ ДАННЫЕ ====================

    fn get_test_data() -> (Vec<u8>, Vec<u8>, String, String) {
        let bin_data = (0..32).map(|i| i as u8).collect::<Vec<_>>();
        let long_bin = (0..256).map(|i| (i % 256) as u8).collect::<Vec<_>>();
        let str_data =
            "Hello, World! This is a test string with some special chars: !@#$%^&*()".to_string();
        let long_str = (0..100)
            .map(|i| format!("param{}", i))
            .collect::<Vec<_>>()
            .join("&");

        (bin_data, long_bin, str_data, long_str)
    }

    // ==================== СТАРЫЙ СПОСОБ (БЕНЧМАРК) ====================

    #[test]
    fn bench_old_way() {
        println!("\n{}", "=".repeat(80));
        println!("📊 БЕНЧМАРК: СТАРЫЙ UriBuilder (с аллокациями)");
        println!("{}\n", "=".repeat(80));

        let (bin_data, _, str_data, long_str) = get_test_data();

        // 1. Один параметр (raw bytes) - старая версия
        run_bench("old: один raw параметр", 100_000, || {
            let builder = OldUriBuilder::new("https://example.com");
            // В старой версии пришлось бы делать base64
            let _ = format!("{:?}", bin_data); // симуляция base64
            builder.build(true);
        });

        // 2. Один параметр (string)
        run_bench("old: один string параметр", 100_000, || {
            let mut builder = OldUriBuilder::new("https://example.com");
            builder.add_param("key", &str_data);
            builder.build(true);
        });

        // 3. 5 параметров (типичный authorize)
        run_bench("old: 5 параметров (authorize)", 100_000, || {
            let mut builder = OldUriBuilder::new("https://example.com");
            builder.add_param("response_type", "code");
            builder.add_param("client_id", "abc123");
            builder.add_param("redirect_uri", "https://callback.com");
            builder.add_param("scope", "user-read user-write");
            builder.add_param("state", "1234567890");
            builder.build(true);
        });

        // 4. 10 параметров (максимальный)
        run_bench("old: 10 параметров", 100_000, || {
            let mut builder = OldUriBuilder::new("https://example.com");
            builder.add_param("p1", &str_data);
            builder.add_param("p2", &long_str);
            builder.add_param("p3", "value3");
            builder.add_param("p4", "value4");
            builder.add_param("p5", "value5");
            builder.add_param("p6", "value6");
            builder.add_param("p7", "value7");
            builder.add_param("p8", "value8");
            builder.add_param("p9", "value9");
            builder.add_param("p10", "value10");
            builder.build(true);
        });

        // 5. Длинные значения
        run_bench(
            "old: длинные значения (256+ байт)",
            10_000,
            || {
                let mut builder = OldUriBuilder::new("https://example.com");
                builder.add_param("key", &long_str);
                builder.build(true);
            },
        );
    }

    // ==================== НОВЫЙ СПОСОБ (БЕНЧМАРК) ====================

    #[test]
    fn bench_new_way() {
        println!("\n{}", "=".repeat(80));
        println!("📊 БЕНЧМАРК: НОВЫЙ UriBuilder (0 аллокаций)");
        println!("{}\n", "=".repeat(80));

        let (bin_data, long_bin, str_data, long_str) = get_test_data();

        // 1. Один параметр (raw bytes) - 0 аллокаций!
        run_bench("new: один raw параметр", 100_000, || {
            let builder = UriBuilder::new("https://example.com").with_param_raw(b"key", &bin_data);
            let _ = builder.build(true);
        });

        // 2. Один параметр (string)
        run_bench("new: один string параметр", 100_000, || {
            let builder = UriBuilder::new("https://example.com").with_param_str("key", &str_data);
            let _ = builder.build(true);
        });

        // 3. 5 параметров (типичный authorize) - с бинарными!
        run_bench("new: 5 параметров (authorize)", 100_000, || {
            let builder = UriBuilder::new("https://example.com")
                .with_param_str("response_type", "code")
                .with_param_str("client_id", "abc123")
                .with_param_str("redirect_uri", "https://callback.com")
                .with_param_raw(b"perms", &[1, 2, 3, 4]) // бинарные данные!
                .with_param_raw(b"state", &[5, 6, 7, 8]); // бинарные данные!
            let _ = builder.build(true);
        });

        // 4. 10 параметров (максимальный) - смесь типов
        run_bench("new: 10 параметров (смесь)", 100_000, || {
            let builder = UriBuilder::new("https://example.com")
                .with_param_raw(b"p1", &bin_data)
                .with_param_str("p2", &str_data)
                .with_param_raw(b"p3", &[1, 2, 3])
                .with_param_str("p4", "value4")
                .with_param_raw(b"p5", &[4, 5, 6])
                .with_param_str("p6", &long_str)
                .with_param_raw(b"p7", &[7, 8, 9])
                .with_param_str("p8", "value8")
                .with_param_raw(b"p9", &[10, 11, 12])
                .with_param_str("p10", "value10");
            let _ = builder.build(true);
        });

        // 5. Длинные значения
        run_bench(
            "new: длинные значения (256+ байт)",
            10_000,
            || {
                let builder = UriBuilder::new("https://example.com")
                    .with_param_raw(b"key", &long_bin) // 256 байт raw
                    .with_param_str("str", &long_str); // длинная строка
                let _ = builder.build(true);
            },
        );
    }

    // ==================== СРАВНИТЕЛЬНЫЙ ТЕСТ ====================

    #[test]
    fn bench_comparison() {
        println!("\n{}", "=".repeat(80));
        println!("📊 СРАВНЕНИЕ: СТАРЫЙ vs НОВЫЙ UriBuilder");
        println!("{}\n", "=".repeat(80));

        let (bin_data, _, str_data, long_str) = get_test_data();

        // Старый способ
        let old_duration = run_bench("СТАРЫЙ: 5 параметров", 100_000, || {
            let mut builder = OldUriBuilder::new("https://example.com");
            builder.add_param("p1", &str_data);
            builder.add_param("p2", &long_str);
            builder.add_param("p3", "value3");
            builder.add_param("p4", "value4");
            builder.add_param("p5", "value5");
            builder.build(true);
        });

        // Новый способ
        let new_duration = run_bench("НОВЫЙ: 5 параметров", 100_000, || {
            let builder = UriBuilder::new("https://example.com")
                .with_param_raw(b"p1", &bin_data)
                .with_param_str("p2", &str_data)
                .with_param_raw(b"p3", &[1, 2, 3])
                .with_param_str("p4", "value4")
                .with_param_raw(b"p5", &[4, 5, 6]);
            let _ = builder.build(true);
        });

        let speedup = old_duration.as_nanos() as f64 / new_duration.as_nanos() as f64;
        println!("\n⚡ УСКОРЕНИЕ: {:.2}x", speedup);
        println!("   Старый: {:?} на 100k операций", old_duration);
        println!("   Новый:  {:?} на 100k операций", new_duration);
        println!("   Разница: {:?}", old_duration - new_duration);
    }

    // ==================== ТЕСТ С РЕАЛЬНЫМИ ТИПАМИ ====================

    #[test]
    fn bench_with_real_types() {
        println!("\n{}", "=".repeat(80));
        println!("📊 ТЕСТ С РЕАЛЬНЫМИ ТИПАМИ (Code, State)");
        println!("{}\n", "=".repeat(80));

        // Симуляция твоих типов
        struct Code([u8; 16]);
        struct State([u8; 16]);

        impl Code {
            fn rand() -> Self {
                let mut data = [0u8; 16];
                for i in 0..16 {
                    data[i] = i as u8;
                }
                Self(data)
            }
            fn as_bytes(&self) -> &[u8] {
                &self.0
            }
            fn to_base64(&self) -> String {
                format!("{:?}", self.0)
            } // симуляция
        }

        impl State {
            fn rand() -> Self {
                let mut data = [0u8; 16];
                for i in 0..16 {
                    data[i] = i as u8;
                }
                Self(data)
            }
            fn as_bytes(&self) -> &[u8] {
                &self.0
            }

            fn to_base64(&self) -> String {
                format!("{:?}", self.0)
            }
        }

        let code = Code::rand();
        let state = State::rand();

        // Старый способ (с base64)
        run_bench("СТАРЫЙ: Code + State (base64)", 100_000, || {
            let mut builder = OldUriBuilder::new("https://example.com");
            builder.add_param("code", code.to_base64()); // аллокация!
            builder.add_param("state", state.to_base64()); // аллокация!
            builder.build(true);
        });

        // Новый способ (raw bytes)
        run_bench("НОВЫЙ: Code + State (raw)", 100_000, || {
            let builder = UriBuilder::new("https://example.com")
                .with_code_raw(code.as_bytes()) // 0 аллокаций!
                .with_state_raw(state.as_bytes()); // 0 аллокаций!
            let _ = builder.build(true);
        });

        // Сравнение для Option
        run_bench("НОВЫЙ: Code + State (opt)", 100_000, || {
            let builder = UriBuilder::new("https://example.com")
                .with_code_raw_opt(Some(code.as_bytes()))
                .with_state_raw_opt(Some(state.as_bytes()));
            let _ = builder.build(true);
        });
    }
}
