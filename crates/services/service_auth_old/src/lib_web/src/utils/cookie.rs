use axum::http::HeaderName;
use std::time::Duration as StdDuration;
use tower_cookies::cookie::time::Duration as TimeDuration;
use tower_cookies::{cookie::SameSite, Cookie, Cookies};

pub(crate) const AUTH_HEADER: HeaderName = HeaderName::from_static("authorization");
pub(crate) const BEARER_PREFIX: &str = "Bearer ";

pub const ACCESS_TOKEN: &str = "access_token";
pub const REFRESH_TOKEN: &str = "refresh_token";

pub const MINUTE: StdDuration = StdDuration::from_secs(60);
pub const HOUR: StdDuration = StdDuration::from_secs(3600);
pub const DAY: StdDuration = StdDuration::from_secs(86400);

#[inline(always)]
fn to_time_duration(d: StdDuration) -> TimeDuration {
    TimeDuration::seconds(d.as_secs() as i64) + TimeDuration::nanoseconds(d.subsec_nanos() as i64)
}

#[inline(always)]
pub fn get_cookie<'a>(cookies: &'a Cookies, key: &'static str) -> Option<Cookie<'a>> {
    cookies.get(key)
}

#[inline(always)]
pub fn set_cookie(
    cookies: &Cookies,
    key: &'static str,
    value: String,
    path: &'static str,
    max_age: StdDuration,
    same_site: SameSite,
) {
    cookies.add(
        Cookie::build((key, value))
            .http_only(true)
            .secure(true)
            .same_site(same_site)
            .path(path)
            .max_age(to_time_duration(max_age))
            .build(),
    );
}

#[inline(always)]
pub fn remove_cookie(cookies: &Cookies, key: &'static str, path: &'static str) {
    cookies.remove(Cookie::build(key).path(path).build());
}

#[inline(always)]
pub fn set_access_token(cookies: &Cookies, token: String, secs: u64) {
    let duration = StdDuration::from_secs(secs);

    set_cookie(cookies, ACCESS_TOKEN, token, "/", duration, SameSite::Lax);
}

#[inline(always)]
pub fn set_refresh_token(cookies: &Cookies, token: String, mins: u64) {
    let duration = StdDuration::from_mins(mins);

    set_cookie(
        cookies,
        REFRESH_TOKEN,
        token,
        "/token",
        duration,
        SameSite::Lax,
    );
}

#[inline(always)]
pub fn remove_access_token(cookies: &Cookies) {
    remove_cookie(cookies, ACCESS_TOKEN, "/");
}

#[inline(always)]
pub fn remove_refresh_token(cookies: &Cookies) {
    remove_cookie(cookies, REFRESH_TOKEN, "/token");
}

#[inline(always)]
pub fn get_refresh_token<'a>(cookies: &'a Cookies) -> Option<Cookie<'a>> {
    get_cookie(cookies, REFRESH_TOKEN)
}

#[inline(always)]
pub fn get_access_token<'a>(cookies: &'a Cookies) -> Option<Cookie<'a>> {
    get_cookie(cookies, ACCESS_TOKEN)
}
