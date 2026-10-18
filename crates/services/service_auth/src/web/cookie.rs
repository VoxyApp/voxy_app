//! Cookie helpers for access/refresh tokens and the OAuth2 CSRF secret.

use lib_utils::time::Duration as StdDuration;

use crate::consts::oauth2;
use crate::oauth2::StateSecret;
use crate::{Error, Result};
use axum::http::HeaderName;
use tower_cookies::Cookies;
use tower_cookies::cookie::{Cookie, SameSite};

// =========================================================================
// Constants
// =========================================================================

pub const ACCESS_TOKEN: &str = "access_token";
pub const REFRESH_TOKEN: &str = "refresh_token";
pub const TMP_TOKEN: &str = "tmp_token";

pub const AUTH_HEADER: HeaderName = HeaderName::from_static("authorization");
pub const BEARER_PREFIX: &str = "Bearer ";
pub const AUTH_SECRET_COOKIE: &str = "auth_secret";

pub const MINUTE: StdDuration = StdDuration::from_secs(60);
pub const HOUR: StdDuration = StdDuration::from_secs(3600);
pub const DAY: StdDuration = StdDuration::from_secs(86400);

// =========================================================================
// Internals
// =========================================================================

#[inline(always)]
fn to_time_duration(d: StdDuration) -> tower_cookies::cookie::time::Duration {
    tower_cookies::cookie::time::Duration::seconds(d.as_secs() as i64)
        + tower_cookies::cookie::time::Duration::nanoseconds(d.subsec_nanos() as i64)
}

#[inline(always)]
fn build_cookie(
    key: &'static str,
    value: String,
    path: &'static str,
    max_age: StdDuration,
    same_site: SameSite,
) -> Cookie<'static> {
    Cookie::build((key, value))
        .http_only(true)
        .secure(true)
        .same_site(same_site)
        .path(path)
        .max_age(to_time_duration(max_age))
        .build()
}

// =========================================================================
// Access token
// =========================================================================

#[inline(always)]
pub fn get_access_token<'a>(cookies: &'a Cookies) -> Option<Cookie<'a>> {
    cookies.get(ACCESS_TOKEN)
}

#[inline(always)]
pub fn set_access_token(cookies: &Cookies, token: String, secs: u64) {
    cookies.add(build_cookie(
        ACCESS_TOKEN,
        token,
        "/",
        StdDuration::from_secs(secs),
        SameSite::Lax,
    ));
}

#[inline(always)]
pub fn remove_access_token(cookies: &Cookies) {
    cookies.remove(Cookie::build(ACCESS_TOKEN).path("/").build());
}

// =========================================================================
// Refresh token
// =========================================================================

#[inline(always)]
pub fn get_refresh_token<'a>(cookies: &'a Cookies) -> Option<Cookie<'a>> {
    cookies.get(REFRESH_TOKEN)
}

#[inline(always)]
pub fn set_refresh_token(cookies: &Cookies, token: String, secs: u64) {
    cookies.add(build_cookie(
        REFRESH_TOKEN,
        token,
        "/token",
        StdDuration::from_secs(secs),
        SameSite::Lax,
    ));
}

#[inline(always)]
pub fn remove_refresh_token(cookies: &Cookies) {
    cookies.remove(Cookie::build(REFRESH_TOKEN).path("/token").build());
}

// =========================================================================
// Tmp token
// =========================================================================

#[inline(always)]
pub fn get_tmp_token<'a>(cookies: &'a Cookies) -> Option<Cookie<'a>> {
    cookies.get(TMP_TOKEN)
}

#[inline(always)]
pub fn set_tmp_token(cookies: &Cookies, token: String) {
    cookies.add(build_cookie(
        TMP_TOKEN,
        token,
        "/",
        StdDuration::from_secs(crate::consts::oauth2::TMP_TOKEN_TTL_SEC as u64),
        SameSite::Lax,
    ));
}

#[inline(always)]
pub fn remove_tmp_token(cookies: &Cookies) {
    cookies.remove(Cookie::build(TMP_TOKEN).path("/").build());
}

// =========================================================================
// Bearer header
// =========================================================================

/// Extract `Bearer <token>` from the `Authorization` header, if present.
#[inline(always)]
pub fn extract_bearer(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get(AUTH_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix(BEARER_PREFIX))
        .map(str::trim)
}

// =========================================================================
// auth_secret (CSRF)
// =========================================================================

/// Установить `auth_secret` cookie. HttpOnly, SameSite=Lax, живёт `oauth2::AUTH_SECRET_TTL_SEC`.
pub fn set_auth_secret(cookies: &Cookies, secret: &StateSecret) {
    let cookie = Cookie::build((AUTH_SECRET_COOKIE, secret.to_base64()))
        .http_only(true)
        .secure(true)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(tower_cookies::cookie::time::Duration::seconds(
            oauth2::AUTH_SECRET_TTL_SEC as i64,
        ))
        .build();

    cookies.add(cookie);
}

pub fn get_auth_secret(cookies: &Cookies) -> Result<StateSecret> {
    let cookie = cookies
        .get(AUTH_SECRET_COOKIE)
        .ok_or_else(|| Error::Auth(lib_auth::errors::FormatError::MissingAuthSecret.into()))?;

    StateSecret::from_base64(cookie.value())
}

pub fn remove_auth_secret(cookies: &Cookies) {
    cookies.remove(Cookie::from(AUTH_SECRET_COOKIE));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oauth2::StateSecret;
    use tower_cookies::Cookies;

    #[test]
    fn access_token_roundtrip() {
        let cookies = Cookies::default();
        set_access_token(&cookies, "abc".into(), 3600);
        assert_eq!(get_access_token(&cookies).unwrap().value(), "abc");
    }

    #[test]
    fn refresh_token_roundtrip() {
        let cookies = Cookies::default();
        set_refresh_token(&cookies, "xyz".into(), 7200);
        assert_eq!(get_refresh_token(&cookies).unwrap().value(), "xyz");
    }

    #[test]
    fn tmop_token_roundtrip() {
        let cookies = Cookies::default();
        set_tmp_token(&cookies, "abc".into());
        assert_eq!(get_tmp_token(&cookies).unwrap().value(), "abc");
    }

    #[test]
    fn auth_secret_roundtrip() {
        let cookies = Cookies::default();
        let secret = StateSecret::try_rand().unwrap();
        set_auth_secret(&cookies, &secret);
        let got = get_auth_secret(&cookies).unwrap();
        assert_eq!(secret.as_ref(), got.as_ref());
    }

    #[test]
    fn get_auth_secret_errors_when_missing() {
        let cookies = Cookies::default();
        assert!(get_auth_secret(&cookies).is_err());
    }

    #[test]
    fn extract_bearer_ok() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            AUTH_HEADER,
            axum::http::HeaderValue::from_static("Bearer abc123"),
        );
        assert_eq!(extract_bearer(&headers), Some("abc123"));
    }

    #[test]
    fn extract_bearer_missing() {
        let headers = axum::http::HeaderMap::new();
        assert!(extract_bearer(&headers).is_none());
    }
}
