use crate::models::auth::authorize::StateSecret;
use lib_web::auth::errors::FormatError;
use lib_web::utils::cookie;
use lib_web::{Error, Result};
use tower_cookies::cookie::SameSite;
use tower_cookies::Cookies;

const AUTH_SECRET: &str = "auth_secret";

/// Установить auth_secret в HttpOnly куку
pub fn set_auth_secret(cookies: &Cookies, secret: &StateSecret) {
    cookie::set_cookie(
        cookies,
        AUTH_SECRET,
        secret.to_base64(),
        "/",
        cookie::MINUTE * 10,
        SameSite::Strict,
    );
}

pub fn remove_auth_secret(cookies: &Cookies) {
    cookie::remove_cookie(cookies, AUTH_SECRET, "/");
}

/// Получить auth_secret из куки
pub fn get_auth_secret(cookies: &Cookies) -> Result<StateSecret> {
    let secret = cookies
        .get(AUTH_SECRET)
        .ok_or_else(|| Error::OAuth2(FormatError::MissingAuthSecret.into()))?;

    StateSecret::from_base64(secret.value())
        .map_err(|_| Error::OAuth2(FormatError::InvalidAuthSecret.into()))
}

#[allow(unused)]
pub fn mask_ip(ip: &Option<String>) -> String {
    if let Some(ip) = ip {
        if let Ok(ip_addr) = ip.parse::<std::net::IpAddr>() {
            match ip_addr {
                std::net::IpAddr::V4(ipv4) => {
                    let octets = ipv4.octets();
                    format!("{}.***.***.{}", octets[0], octets[3])
                }
                std::net::IpAddr::V6(ipv6) => {
                    format!("{}::***", ipv6.segments()[0])
                }
            }
        } else {
            "invalid".to_string()
        }
    } else {
        "none".to_string()
    }
}
