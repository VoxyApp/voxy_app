#![allow(unused)]

use lib_auth::{token::TokenRequest, GrantType};
use lib_protocol::uuid::Uuid;
use regex::Regex;
use std::collections::HashSet;
use validator::ValidationErrors;

use crate::{
    oauth2::passwords,
    validate::{validate_string_field, validation_error, RANDOM_STRING_REGEX},
};

lazy_static::lazy_static! {
    static ref USERNAME_REGEX: Regex = Regex::new(r"^[A-Za-z][A-Za-z0-9_]{2,31}$").unwrap();
    // Пароль: минимум 8, максимум 128, хотя бы одна буква и одна цифра
    static ref PASSWORD_LETTER_REGEX: Regex = Regex::new(r"[A-Za-z]").unwrap();
    static ref PASSWORD_DIGIT_REGEX: Regex = Regex::new(r"\d").unwrap();
    static ref B64U_REGEX: Regex = Regex::new(r"^[A-Za-z0-9\-_]+$").unwrap();
}

/// Проверка client_id: должен быть валидным UUID в формате base58 (b58u)
pub fn client_id(errors: &mut ValidationErrors, client_id: &str) {
    if Uuid::parse_str(&client_id).is_err() {
        errors.add(
            "client_id",
            validation_error("uuid", "client_id must be a valid UUID"),
        );
    }
}

/// Проверка redirect_uri: валидный абсолютный URI, https или http://localhost
pub fn redirect_uri(errors: &mut ValidationErrors, redirect_uri: &str) {
    match url::Url::parse(redirect_uri) {
        Err(_) => {
            errors.add(
                "redirect_uri",
                validation_error("url", "redirect_uri must be a valid URI"),
            );
        }
        Ok(uri) => {
            let scheme = uri.scheme();
            let host = uri.host_str().unwrap_or("");
            if !(scheme == "https" || (scheme == "http" && host == "localhost")) {
                errors.add(
                    "redirect_uri",
                    validation_error("url", "redirect_uri must use https (except localhost)"),
                );
            }
        }
    }
}

/// Проверка client_secret: min 20, max 128, trimmed
pub fn client_secret(errors: &mut ValidationErrors, client_secret: &Option<String>) {
    let Some(client_secret) = client_secret else {
        return;
    };

    validate_string_field(errors, "client_secret", client_secret, 20, 128, Some(&RANDOM_STRING_REGEX),
    "client_secret must be a string, contains only next symbols `ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~`");
}

/// Проверка code: min 43, max 43, trimmed
pub fn code(errors: &mut ValidationErrors, code: &Option<String>) {
    let Some(code) = code else {
        return;
    };

    validate_string_field(errors, "code", code, 43, 43, Some(&RANDOM_STRING_REGEX),
    "code must be a string, contains only next symbols `ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~`");
}

/// Проверка state: min 20, max 128, trimmed
pub fn state(errors: &mut ValidationErrors, state: &str) {
    validate_string_field(errors, "state", state, 20, 128, Some(&RANDOM_STRING_REGEX),
    "code must be a string, contains only next symbols `ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~`");
}

/// Проверка scope: если есть, не более 256 символов, не более 20 scopes, не содержит пустых
pub fn scope(errors: &mut ValidationErrors, scope: &Option<String>) {
    let Some(scope) = scope else {
        return;
    };

    if scope.trim().is_empty() {
        errors.add(
            "scope",
            validation_error("length", "scope must not be empty if provided"),
        );
    }

    if scope.len() > 256 {
        errors.add(
            "scope",
            validation_error("length", "scope must be at most 256 characters"),
        );
    }

    if scope.contains("  ") || scope.starts_with(' ') || scope.ends_with(' ') {
        errors.add(
            "scope",
            validation_error("format", "scope contains empty value"),
        );
    }

    if scope.split_whitespace().count() > 20 {
        errors.add(
            "scope",
            validation_error("count", "too many scopes requested"),
        );
    }
}

/// Проверка code_challenge: если Some, min 43, max 43, trimmed
pub fn code_challenge(errors: &mut ValidationErrors, code_challenge: &Option<String>) {
    let Some(code_challenge) = code_challenge else {
        return;
    };

    validate_string_field(
        errors,
        "code_challenge",
        code_challenge,
        43,
        43,
        Some(&B64U_REGEX),
        "code_challenge must be a valid b64u string",
    );
}

/// Проверка client_secret: min 43, max 128, trimmed
pub fn code_verifier(errors: &mut ValidationErrors, code_verifier: &Option<String>) {
    let Some(code_verifier) = code_verifier else {
        return;
    };
    validate_string_field(errors, "code_verifier", code_verifier, 43, 128, Some(&RANDOM_STRING_REGEX),
    "code_verifier must be a string, contains only next symbols `ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~`");
}

/// Проверка nonce: если Some, min 20, max 128, trimmed
pub fn nonce(errors: &mut ValidationErrors, nonce: &Option<String>) {
    let Some(nonce) = nonce else {
        return;
    };

    validate_string_field(errors, "nonce", nonce, 20, 128, None, "");
}

/// Проверка password: min 8, max 128, хотя бы одна буква и одна цифра и не находится в распространенных паролях
pub fn password(errors: &mut ValidationErrors, password: &str, check_common: bool) {
    validate_string_field(errors, "password", password, 8, 128, None, "");

    if !PASSWORD_LETTER_REGEX.is_match(password) {
        errors.add(
            "password",
            validation_error(
                "password_letter",
                "password must contain at least one letter",
            ),
        );
    }
    if !PASSWORD_DIGIT_REGEX.is_match(password) {
        errors.add(
            "password",
            validation_error("password_digit", "password must contain at least one digit"),
        );
    }

    if check_common && passwords::is_common_password(password) {
        errors.add(
                "password",
                validation_error(
                    "password_common",
                    "This password is too common and easy to guess. Please choose a more unique password.",
                ),
            );
    }
}

/// Проверка username: min 3, max 32, regex ^[A-Za-z][A-Za-z0-9_]{2,31}$
pub fn username(errors: &mut ValidationErrors, username: &str) {
    validate_string_field(
        errors,
        "username",
        username,
        3,
        32,
        Some(&USERNAME_REGEX),
        "username must start with a letter and contain only letters, digits, or underscores",
    );
}

// region:    --- Tests

#[cfg(test)]
mod tests {
    use lib_auth::CodeChallengeMethod;

    use super::*;

    use lib_utils::generate_random_string;
    use validator::ValidationErrors;

    #[test]
    fn test_client_id_invalid() {
        let mut errors = ValidationErrors::new();
        client_id(&mut errors, "not_base58_uuid");
        assert!(
            errors.field_errors().contains_key("client_id")
                || errors.field_errors().contains_key("uuid")
        );
    }

    #[test]
    fn test_redirect_uri_valid_https() {
        let mut errors = ValidationErrors::new();
        redirect_uri(&mut errors, "https://example.com/cb");
        assert!(errors.is_empty());
    }

    #[test]
    fn test_redirect_uri_valid_localhost_http() {
        let mut errors = ValidationErrors::new();
        redirect_uri(&mut errors, "http://localhost:8080/cb");
        assert!(errors.is_empty());
    }

    #[test]
    fn test_redirect_uri_invalid_scheme() {
        let mut errors = ValidationErrors::new();
        redirect_uri(&mut errors, "ftp://example.com/cb");
        assert!(errors.field_errors().contains_key("redirect_uri"));
    }

    #[test]
    fn test_redirect_uri_invalid_url() {
        let mut errors = ValidationErrors::new();
        redirect_uri(&mut errors, "not a url");
        assert!(errors.field_errors().contains_key("redirect_uri"));
    }

    #[test]
    fn test_state_too_long() {
        let mut errors = ValidationErrors::new();

        // more than 128 symbols
        state(&mut errors, &generate_random_string(129));

        assert!(errors.field_errors().contains_key("state"));
    }

    #[test]
    fn test_state_too_short() {
        let mut errors = ValidationErrors::new();
        // less than 20 symbols
        state(&mut errors, &generate_random_string(19));
        assert!(errors.field_errors().contains_key("state"));
    }

    #[test]
    fn test_state_valid() {
        let mut errors = ValidationErrors::new();

        // 20 symbols
        state(&mut errors, &generate_random_string(20));
        // 128 symbols
        state(&mut errors, &generate_random_string(128));

        assert!(errors.is_empty());
    }

    #[test]
    fn test_state_empty() {
        let mut errors = ValidationErrors::new();
        state(&mut errors, "");
        assert!(errors.field_errors().contains_key("state"));
    }

    #[test]
    fn test_scope_valid() {
        let mut errors = ValidationErrors::new();
        scope(&mut errors, &Some("openid profile email".to_string()));
        assert!(errors.is_empty());
    }

    #[test]
    fn test_scope_too_long() {
        let mut errors = ValidationErrors::new();
        scope(&mut errors, &Some("a".repeat(257)));
        assert!(errors.field_errors().contains_key("scope"));
    }

    #[test]
    fn test_scope_too_many_scopes() {
        let mut errors = ValidationErrors::new();
        let scopes = (0..21)
            .map(|i| format!("s{}", i))
            .collect::<Vec<_>>()
            .join(" ");
        scope(&mut errors, &Some(scopes));
        assert!(errors.field_errors().contains_key("scope"));
    }

    #[test]
    fn test_scope_empty_value() {
        let mut errors = ValidationErrors::new();
        scope(&mut errors, &Some("openid  profile".to_string()));
        assert!(errors.field_errors().contains_key("scope"));
    }

    // #[test]
    // fn test_code_challenge_valid() {
    //     let mut errors = ValidationErrors::new();

    //     // 43 symbols
    //     let (_, challenge) = CodeChallengeMethod::S256.generate(43);
    //     code_challenge(&mut errors, &Some(challenge));

    //     // 128 symbols
    //     let (_, challenge) = CodeChallengeMethod::S256.generate(128);
    //     code_challenge(&mut errors, &Some(challenge));

    //     assert!(errors.is_empty());
    // }

    #[test]
    fn test_code_challenge_empty() {
        let mut errors = ValidationErrors::new();
        code_challenge(&mut errors, &Some("".to_string()));
        assert!(errors.field_errors().contains_key("code_challenge"));
    }

    #[test]
    fn test_code_challenge_length() {
        let mut errors = ValidationErrors::new();

        code_challenge(&mut errors, &Some(generate_random_string(42)));
        code_challenge(&mut errors, &Some(generate_random_string(44)));

        assert!(errors.field_errors().contains_key("code_challenge"));
    }

    #[test]
    fn test_nonce_valid() {
        let mut errors = ValidationErrors::new();

        // 20 symbols
        nonce(&mut errors, &Some(generate_random_string(20)));

        // 128 symbols
        nonce(&mut errors, &Some(generate_random_string(128)));

        assert!(errors.is_empty());
    }

    #[test]
    fn test_nonce_empty() {
        let mut errors = ValidationErrors::new();
        nonce(&mut errors, &Some("".to_string()));
        assert!(errors.field_errors().contains_key("nonce"));
    }

    #[test]
    fn test_nonce_too_short() {
        let mut errors = ValidationErrors::new();
        nonce(&mut errors, &Some(generate_random_string(19)));
        assert!(errors.field_errors().contains_key("nonce"));
    }

    #[test]
    fn test_nonce_too_long() {
        let mut errors = ValidationErrors::new();
        nonce(&mut errors, &Some(generate_random_string(129)));
        assert!(errors.field_errors().contains_key("nonce"));
    }

    #[test]
    fn test_password_valid() {
        let mut errors = ValidationErrors::new();
        password(&mut errors, "Password123!", true);
        assert!(errors.is_empty());
    }

    #[test]
    fn test_password_too_short() {
        let mut errors = ValidationErrors::new();
        password(&mut errors, "1234567", true);
        assert!(errors.field_errors().contains_key("password"));
    }

    #[test]
    fn test_password_no_digit() {
        let mut errors = ValidationErrors::new();
        password(&mut errors, "PasswordOnly", true);
        assert!(errors.field_errors().contains_key("password"));
    }

    #[test]
    fn test_password_no_letter() {
        let mut errors = ValidationErrors::new();
        password(&mut errors, "1234567890", true);
        assert!(errors.field_errors().contains_key("password"));
    }

    #[test]
    fn test_password_too_long() {
        let mut errors = ValidationErrors::new();
        password(&mut errors, &"A1".repeat(65), true);
        assert!(errors.field_errors().contains_key("password"));
    }

    #[test]
    fn test_username_valid() {
        let mut errors = ValidationErrors::new();
        username(&mut errors, "Valid_User1");
        assert!(errors.is_empty());
    }

    #[test]
    fn test_username_too_short() {
        let mut errors = ValidationErrors::new();
        username(&mut errors, "ab");
        assert!(errors.field_errors().contains_key("username"));
    }

    #[test]
    fn test_username_invalid_format() {
        let mut errors = ValidationErrors::new();
        username(&mut errors, "1badusername");
        assert!(errors.field_errors().contains_key("username"));
    }

    #[test]
    fn test_username_too_long() {
        let mut errors = ValidationErrors::new();
        username(&mut errors, &"a".repeat(33));
        assert!(errors.field_errors().contains_key("username"));
    }

    #[test]
    fn test_code_valid() {
        let mut errors = ValidationErrors::new();

        // 43 symbols
        code(&mut errors, &Some(generate_random_string(43)));

        assert!(errors.is_empty());
    }

    #[test]
    fn test_code_empty() {
        let mut errors = ValidationErrors::new();
        code(&mut errors, &Some("".to_string()));
        assert!(errors.field_errors().contains_key("code"));
    }

    #[test]
    fn test_code_length() {
        let mut errors = ValidationErrors::new();

        code(&mut errors, &Some(generate_random_string(42)));
        code(&mut errors, &Some(generate_random_string(44)));

        assert!(errors.field_errors().contains_key("code"));
    }

    #[test]
    fn test_code_verifier_valid() {
        let mut errors = ValidationErrors::new();

        // 20 symbols
        code_verifier(&mut errors, &Some(generate_random_string(43)));

        // 128 symbols
        code_verifier(&mut errors, &Some(generate_random_string(128)));

        assert!(errors.is_empty());
    }

    #[test]
    fn test_code_verifier_empty() {
        let mut errors = ValidationErrors::new();
        code_verifier(&mut errors, &Some("".to_string()));
        assert!(errors.field_errors().contains_key("code_verifier"));
    }

    #[test]
    fn test_code_verifier_length() {
        let mut errors = ValidationErrors::new();

        code_verifier(&mut errors, &Some(generate_random_string(42)));
        code_verifier(&mut errors, &Some(generate_random_string(129)));

        assert!(errors.field_errors().contains_key("code_verifier"));
    }
}

// endregion: --- Tests
