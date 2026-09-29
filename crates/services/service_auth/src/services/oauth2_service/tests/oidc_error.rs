use super::*;
use lib_auth::{RedirectUri, State};

#[test]
fn to_url_basic() {
    let err = OidcErrorRedirect::new(
        RedirectUri::from_str("https://client.example/cb"),
        "login_required",
        None,
        &State::try_rand().unwrap(),
    );

    let url = err.to_url().unwrap();
    assert!(url.starts_with("https://client.example/cb?"), "url = {url}");
    assert!(url.contains("error=login_required"), "url = {url}");
    assert!(url.contains("state="), "url = {url}");
    assert!(!url.contains("error_description"), "url = {url}");
}

#[test]
fn to_url_with_description() {
    let err = OidcErrorRedirect::new(
        RedirectUri::from_str("https://client.example/cb"),
        "consent_required",
        Some("Consent required"),
        &State::try_rand().unwrap(),
    );

    let url = err.to_url().unwrap();
    assert!(url.contains("error=consent_required"), "url = {url}");
    assert!(url.contains("error_description="), "url = {url}");
    assert!(url.contains("Consent"), "url = {url}");
    assert!(url.contains("state="), "url = {url}");
}

#[test]
fn to_url_preserves_existing_query() {
    let err = OidcErrorRedirect::new(
        RedirectUri::from_str("https://client.example/cb?foo=bar"),
        "login_required",
        None,
        &State::try_rand().unwrap(),
    );

    let url = err.to_url().unwrap();
    assert!(url.contains("foo=bar"), "url = {url}");
    assert!(url.contains("error=login_required"), "url = {url}");
}

#[test]
fn state_is_base64_of_original() {
    let original = State::try_rand().unwrap();
    let expected_state = original.to_base64();

    let err = OidcErrorRedirect::new(
        RedirectUri::from_str("https://client.example/cb"),
        "login_required",
        None,
        &original,
    );

    assert_eq!(err.state, expected_state);
}

#[test]
fn url_encodes_description() {
    let err = OidcErrorRedirect::new(
        RedirectUri::from_str("https://client.example/cb"),
        "consent_required",
        Some("Consent is required but prompt=none"),
        &State::try_rand().unwrap(),
    );

    let url = err.to_url().unwrap();

    // Пробелы не должны остаться сырыми. Допускаем оба валидных
    // encoding'а для query: `%20` (RFC 3986) и `+` (form-urlencoded).
    assert!(!url.contains("Consent is required"), "url = {url}");
    assert!(
        url.contains("Consent%20is%20required") || url.contains("Consent+is+required"),
        "url = {url}",
    );

    // `=` внутри значения должен быть закодирован — иначе он разорвёт query.
    assert!(url.contains("prompt%3Dnone"), "url = {url}");
}
