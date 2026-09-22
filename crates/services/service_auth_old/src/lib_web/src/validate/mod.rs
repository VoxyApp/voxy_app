mod error;
mod validated;

pub use error::{Error, Result};
pub use validated::Validated;
pub use validator;

use regex::Regex;
use std::borrow::Cow;
use validator::{ValidationError, ValidationErrors};

lazy_static::lazy_static! {
    pub static ref RANDOM_STRING_REGEX: Regex = Regex::new(r"^[A-Za-z0-9\-._~]{1,128}$").unwrap();
}

pub fn validation_error(
    code: &'static str,
    message: impl Into<Cow<'static, str>>,
) -> ValidationError {
    let mut error = ValidationError::new(code);
    error.message = Some(message.into());
    error
}

/// Вспомогательная функция для проверки строки: не пуста, длина <= max_len, опционально regex
pub fn validate_string_field(
    errors: &mut ValidationErrors,
    field_name: &'static str,
    value: &str,
    min_len: usize,
    max_len: usize,
    regex: Option<&regex::Regex>,
    regex_msg: &'static str,
) {
    let trimmed = value.trim();
    if trimmed.len() < min_len {
        errors.add(
            field_name,
            validation_error(
                "length",
                format!("{field_name} must be at least {min_len} characters"),
            ),
        );
    } else if trimmed.len() > max_len {
        errors.add(
            field_name,
            validation_error(
                "length",
                format!("{field_name} must be at least {max_len} characters"),
            ),
        );
    }
    if let Some(re) = regex {
        if !re.is_match(trimmed) {
            errors.add(field_name, validation_error("regex", regex_msg));
        }
    }
}

/// Проверка согласованности двух Option<T>: либо оба Some, либо оба None
pub fn validate_option_pair<T1, T2>(
    errors: &mut ValidationErrors,
    field1: &'static str,
    field2: &'static str,
    v1: &Option<T1>,
    v2: &Option<T2>,
    msg: &'static str,
) {
    match (v1, v2) {
        (Some(_), None) | (None, Some(_)) => {
            let err = validation_error("pair", msg);
            errors.add(field1, err.clone());
            errors.add(field2, err);
        }
        _ => {}
    }
}
