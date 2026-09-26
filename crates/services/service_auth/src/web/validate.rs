//! OAuth 2.1 parameter validation.
//!
//! Портировано из `lib_web::oauth2::validate` с правками под OAuth 2.1:
//! - `redirect_uri` — только https (кроме localhost), без fragment.
//! - `code_challenge` — только S256, ровно 43 base64url-символа.
//! - `code_verifier` — 43–128 unreserved, RFC 7636.
//! - `state` — 20–128 unreserved.
//! - `nonce` — опционально, 20–128.
//! - `scope` — RFC 6749 scope-token, ≤ 20 значений.
//!
//! Все функции пишут в переданный `ValidationErrors` и не возвращают
//! `Result` — это позволяет собирать все ошибки за один проход.

#![allow(unused)]

use lib_protocol::uuid::Uuid;
use regex::Regex;
use std::sync::OnceLock;
use validator::{ValidationError, ValidationErrors};

use super::passwords;

// =============================================================
// Regex-ы
// =============================================================

fn username_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z][A-Za-z0-9_]{2,31}$").unwrap())
}

fn password_letter_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[A-Za-z]").unwrap())
}

fn password_digit_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\d").unwrap())
}

/// RFC 7636 unreserved: ALPHA / DIGIT / "-" / "." / "_" / "~"
fn unreserved_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9\-._~]+$").unwrap())
}

/// RFC 7636 base64url: ALPHA / DIGIT / "-" / "_"
fn base64url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9\-_]+$").unwrap())
}

/// RFC 6749 scope-token: %x21 / %x23-5B / %x5D-7E
fn scope_token_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[\x21\x23-\x5B\x5D-\x7E]+$").unwrap())
}

// =============================================================
// Helpers
// =============================================================

fn err(code: &'static str, msg: impl Into<std::borrow::Cow<'static, str>>) -> ValidationError {
    let mut e = ValidationError::new(code);
    e.message = Some(msg.into());
    e
}

fn check_len(
    errors: &mut ValidationErrors,
    field: &'static str,
    value: &str,
    min: usize,
    max: usize,
) {
    let n = value.len();
    if n < min {
        errors.add(
            field,
            err(
                "length",
                format!("{field} must be at least {min} characters"),
            ),
        );
    } else if n > max {
        errors.add(
            field,
            err(
                "length",
                format!("{field} must be at most {max} characters"),
            ),
        );
    }
}

fn check_regex(
    errors: &mut ValidationErrors,
    field: &'static str,
    value: &str,
    re: &Regex,
    msg: &'static str,
) {
    if !re.is_match(value) {
        errors.add(field, err("format", msg));
    }
}

// =============================================================
// client_id
// =============================================================

pub fn client_id(errors: &mut ValidationErrors, value: &str) {
    if Uuid::parse_str(value).is_err() {
        errors.add("client_id", err("uuid", "client_id must be a valid UUID"));
    }
}

// =============================================================
// redirect_uri (OAuth 2.1: https only, localhost exception)
// =============================================================

pub fn redirect_uri(errors: &mut ValidationErrors, value: &str) {
    let parsed = match url::Url::parse(value) {
        Ok(u) => u,
        Err(_) => {
            errors.add(
                "redirect_uri",
                err("url", "redirect_uri must be a valid absolute URI"),
            );
            return;
        }
    };

    let scheme = parsed.scheme();
    let host = parsed.host_str().unwrap_or("");

    // OAuth 2.1: только https, кроме loopback.
    let is_loopback = matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1");
    let scheme_ok = scheme == "https" || (scheme == "http" && is_loopback);

    if !scheme_ok {
        errors.add(
            "redirect_uri",
            err(
                "scheme",
                "redirect_uri must use https (http allowed only for loopback)",
            ),
        );
    }

    if parsed.fragment().is_some() {
        errors.add(
            "redirect_uri",
            err("fragment", "redirect_uri must not contain a fragment"),
        );
    }
}

// =============================================================
// state (RFC 6749 §10.12)
// =============================================================

pub fn state(errors: &mut ValidationErrors, value: &str) {
    check_len(errors, "state", value, 20, 128);
    check_regex(
        errors,
        "state",
        value,
        unreserved_regex(),
        "state must contain only unreserved characters (A-Za-z0-9-._~)",
    );
}

// =============================================================
// nonce (OIDC, optional)
// =============================================================

pub fn nonce(errors: &mut ValidationErrors, value: &str) {
    check_len(errors, "nonce", value, 20, 128);
    check_regex(
        errors,
        "nonce",
        value,
        unreserved_regex(),
        "nonce must contain only unreserved characters (A-Za-z0-9-._~)",
    );
}

// =============================================================
// scope (RFC 6749 §3.3)
// =============================================================

pub fn scope(errors: &mut ValidationErrors, value: &str) {
    if value.trim().is_empty() {
        errors.add("scope", err("length", "scope must not be empty"));
        return;
    }

    if value.len() > 256 {
        errors.add(
            "scope",
            err("length", "scope must be at most 256 characters"),
        );
    }

    let tokens: Vec<&str> = value.split_ascii_whitespace().collect();

    if tokens.len() > 20 {
        errors.add("scope", err("count", "too many scopes requested"));
    }

    let re = scope_token_regex();
    for t in &tokens {
        if !re.is_match(t) {
            errors.add(
                "scope",
                err(
                    "format",
                    format!("invalid scope-token: '{t}' (RFC 6749 §3.3)"),
                ),
            );
        }
    }
}

// =============================================================
// code_challenge (PKCE, S256)
// =============================================================

pub fn code_challenge(errors: &mut ValidationErrors, value: &str) {
    if value.len() != 43 {
        errors.add(
            "code_challenge",
            err(
                "length",
                "code_challenge must be exactly 43 characters (base64url of SHA-256)",
            ),
        );
        return;
    }
    check_regex(
        errors,
        "code_challenge",
        value,
        base64url_regex(),
        "code_challenge must be base64url (A-Za-z0-9-_)",
    );
}

// =============================================================
// code_verifier (PKCE)
// =============================================================

pub fn code_verifier(errors: &mut ValidationErrors, value: &str) {
    check_len(errors, "code_verifier", value, 43, 128);
    check_regex(
        errors,
        "code_verifier",
        value,
        unreserved_regex(),
        "code_verifier must contain only unreserved characters (A-Za-z0-9-._~)",
    );
}

// =============================================================
// code (authorization code)
// =============================================================

pub fn code(errors: &mut ValidationErrors, value: &str) {
    // code — base64url(encrypted PackedTokenState). Длина переменная,
    // но точно не пустая. Верхняя граница — защита от DoS.
    if value.is_empty() {
        errors.add("code", err("length", "code must not be empty"));
        return;
    }
    if value.len() > 2048 {
        errors.add("code", err("length", "code is too long"));
    }
    check_regex(
        errors,
        "code",
        value,
        base64url_regex(),
        "code must be base64url (A-Za-z0-9-_)",
    );
}

// =============================================================
// client_secret
// =============================================================

pub fn client_secret(errors: &mut ValidationErrors, value: &str) {
    check_len(errors, "client_secret", value, 20, 128);
    check_regex(
        errors,
        "client_secret",
        value,
        unreserved_regex(),
        "client_secret must contain only unreserved characters (A-Za-z0-9-._~)",
    );
}

// =============================================================
// username
// =============================================================

pub fn username(errors: &mut ValidationErrors, value: &str) {
    check_len(errors, "username", value, 3, 32);
    check_regex(
        errors,
        "username",
        value,
        username_regex(),
        "username must start with a letter and contain only letters, digits, underscores",
    );
}

// =============================================================
// password (with common-password check)
// =============================================================

pub fn password(errors: &mut ValidationErrors, value: &str, check_common: bool) {
    check_len(errors, "password", value, 8, 128);

    if !password_letter_regex().is_match(value) {
        errors.add(
            "password",
            err("letter", "password must contain at least one letter"),
        );
    }
    if !password_digit_regex().is_match(value) {
        errors.add(
            "password",
            err("digit", "password must contain at least one digit"),
        );
    }

    if check_common && passwords::is_common_password(value) {
        errors.add(
            "password",
            err(
                "common",
                "this password is too common, choose a more unique one",
            ),
        );
    }
}

// =============================================================
// Tests
// =============================================================

#[cfg(test)]
mod tests {
    use super::*;
    use validator::ValidationErrors;

    fn ok(errors: &ValidationErrors) -> bool {
        errors.is_empty()
    }

    fn has(errors: &ValidationErrors, field: &str) -> bool {
        errors.field_errors().contains_key(field)
    }

    // --- redirect_uri ---

    #[test]
    fn redirect_https_ok() {
        let mut e = ValidationErrors::new();
        redirect_uri(&mut e, "https://example.com/cb");
        assert!(ok(&e));
    }

    #[test]
    fn redirect_localhost_http_ok() {
        let mut e = ValidationErrors::new();
        redirect_uri(&mut e, "http://localhost:8080/cb");
        assert!(ok(&e));
    }

    #[test]
    fn redirect_127_ok() {
        let mut e = ValidationErrors::new();
        redirect_uri(&mut e, "http://127.0.0.1:8080/cb");
        assert!(ok(&e));
    }

    #[test]
    fn redirect_http_non_loopback_rejected() {
        let mut e = ValidationErrors::new();
        redirect_uri(&mut e, "http://example.com/cb");
        assert!(has(&e, "redirect_uri"));
    }

    #[test]
    fn redirect_fragment_rejected() {
        let mut e = ValidationErrors::new();
        redirect_uri(&mut e, "https://example.com/cb#frag");
        assert!(has(&e, "redirect_uri"));
    }

    #[test]
    fn redirect_invalid_url_rejected() {
        let mut e = ValidationErrors::new();
        redirect_uri(&mut e, "not a url");
        assert!(has(&e, "redirect_uri"));
    }

    // --- state ---

    #[test]
    fn state_ok() {
        let mut e = ValidationErrors::new();
        state(&mut e, "0123456789012345678901234567890123456789");
        assert!(ok(&e));
    }

    #[test]
    fn state_too_short() {
        let mut e = ValidationErrors::new();
        state(&mut e, "short");
        assert!(has(&e, "state"));
    }

    #[test]
    fn state_bad_chars() {
        let mut e = ValidationErrors::new();
        state(&mut e, "0123456789 0123456789 0123456789");
        assert!(has(&e, "state"));
    }

    // --- code_challenge ---

    #[test]
    fn challenge_ok() {
        let mut e = ValidationErrors::new();
        code_challenge(&mut e, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert!(ok(&e));
    }

    #[test]
    fn challenge_wrong_len() {
        let mut e = ValidationErrors::new();
        code_challenge(&mut e, "too-short");
        assert!(has(&e, "code_challenge"));
    }

    // --- code_verifier ---

    #[test]
    fn verifier_ok() {
        let mut e = ValidationErrors::new();
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        code_verifier(&mut e, v);
        assert!(ok(&e));
    }

    #[test]
    fn verifier_too_short() {
        let mut e = ValidationErrors::new();
        code_verifier(&mut e, "short");
        assert!(has(&e, "code_verifier"));
    }

    // --- scope ---

    #[test]
    fn scope_ok() {
        let mut e = ValidationErrors::new();
        scope(&mut e, "openid profile email");
        assert!(ok(&e));
    }

    #[test]
    fn scope_too_many() {
        let mut e = ValidationErrors::new();
        let s = (0..21)
            .map(|i| format!("s{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        scope(&mut e, &s);
        assert!(has(&e, "scope"));
    }

    #[test]
    fn scope_empty() {
        let mut e = ValidationErrors::new();
        scope(&mut e, "");
        assert!(has(&e, "scope"));
    }

    // --- password ---

    #[test]
    fn password_ok() {
        let mut e = ValidationErrors::new();
        password(&mut e, "Password123", false);
        assert!(ok(&e));
    }

    #[test]
    fn password_no_digit() {
        let mut e = ValidationErrors::new();
        password(&mut e, "PasswordOnly", false);
        assert!(has(&e, "password"));
    }

    #[test]
    fn password_no_letter() {
        let mut e = ValidationErrors::new();
        password(&mut e, "1234567890", false);
        assert!(has(&e, "password"));
    }

    // --- username ---

    #[test]
    fn username_ok() {
        let mut e = ValidationErrors::new();
        username(&mut e, "alice_99");
        assert!(ok(&e));
    }

    #[test]
    fn username_start_digit_rejected() {
        let mut e = ValidationErrors::new();
        username(&mut e, "1alice");
        assert!(has(&e, "username"));
    }

    // --- client_id ---

    #[test]
    fn client_id_valid_uuid_ok() {
        let mut e = ValidationErrors::new();
        let uuid = lib_protocol::uuid::Uuid::now_v7().to_string();
        client_id(&mut e, &uuid);
        assert!(ok(&e));
    }

    #[test]
    fn client_id_invalid_rejected() {
        let mut e = ValidationErrors::new();
        client_id(&mut e, "not-a-uuid");
        assert!(has(&e, "client_id"));
    }

    // --- nonce ---

    #[test]
    fn nonce_ok() {
        let mut e = ValidationErrors::new();
        nonce(&mut e, "0123456789012345678901234567890123456789");
        assert!(ok(&e));
    }

    #[test]
    fn nonce_too_short() {
        let mut e = ValidationErrors::new();
        nonce(&mut e, "short");
        assert!(has(&e, "nonce"));
    }

    #[test]
    fn nonce_too_long() {
        let mut e = ValidationErrors::new();
        nonce(&mut e, &"a".repeat(129));
        assert!(has(&e, "nonce"));
    }

    // --- code ---

    #[test]
    fn code_ok() {
        let mut e = ValidationErrors::new();
        code(&mut e, "some-base64url-code");
        assert!(ok(&e));
    }

    #[test]
    fn code_empty_rejected() {
        let mut e = ValidationErrors::new();
        code(&mut e, "");
        assert!(has(&e, "code"));
    }

    #[test]
    fn code_too_long_rejected() {
        let mut e = ValidationErrors::new();
        code(&mut e, &"a".repeat(2049));
        assert!(has(&e, "code"));
    }

    // --- client_secret ---

    #[test]
    fn client_secret_ok() {
        let mut e = ValidationErrors::new();
        client_secret(&mut e, &"A1".repeat(20));
        assert!(ok(&e));
    }

    #[test]
    fn client_secret_too_short() {
        let mut e = ValidationErrors::new();
        client_secret(&mut e, "short");
        assert!(has(&e, "client_secret"));
    }

    #[test]
    fn client_secret_bad_chars_rejected() {
        let mut e = ValidationErrors::new();
        client_secret(&mut e, "has space in it 1234567890123");
        assert!(has(&e, "client_secret"));
    }
}
