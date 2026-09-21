use axum::{
    extract::{FromRequest, FromRequestParts, Request},
    http::{request::Parts, StatusCode},
    response::{IntoResponse, Response},
};
use axum_valid::HasValidate;
use std::fmt::Debug;
use tracing::debug;
use validator::{Validate, ValidationErrors};

#[derive(Debug)]
pub struct Validated<E>(pub E);

// Реализация для частей запроса (без привязки к ValidatedFields)
impl<State, Extractor> FromRequestParts<State> for Validated<Extractor>
where
    State: Send + Sync,
    Extractor: HasValidate + FromRequestParts<State>,
    Extractor::Validate: Validate,
{
    type Rejection = ValidationError;

    async fn from_request_parts(parts: &mut Parts, state: &State) -> Result<Self, Self::Rejection> {
        debug!("{:<12} - validating", "VALIDATOR");

        match Extractor::from_request_parts(parts, state).await {
            Ok(inner) => {
                inner
                    .get_validate()
                    .validate()
                    .map_err(ValidationError::ValidationFailed)?;

                Ok(Validated(inner))
            }
            Err(_) => {
                let missing_fields = vec!["One or more required fields are missing".to_string()];
                Err(ValidationError::ExtractionFailed(missing_fields))
            }
        }
    }
}

// Реализация для полного запроса (без привязки к ValidatedFields)
impl<State, Extractor> FromRequest<State> for Validated<Extractor>
where
    State: Send + Sync,
    Extractor: HasValidate + FromRequest<State>,
    Extractor::Validate: Validate,
{
    type Rejection = ValidationError;

    async fn from_request(req: Request, state: &State) -> Result<Self, Self::Rejection> {
        debug!("{:<12} - validating", "VALIDATOR");

        match Extractor::from_request(req, state).await {
            Ok(inner) => {
                inner
                    .get_validate()
                    .validate()
                    .map_err(ValidationError::ValidationFailed)?;

                Ok(Validated(inner))
            }
            Err(_) => {
                let missing_fields = vec!["One or more required fields are missing".to_string()];
                Err(ValidationError::ExtractionFailed(missing_fields))
            }
        }
    }
}

pub enum ValidationError {
    ExtractionFailed(Vec<String>),
    ValidationFailed(ValidationErrors),
}

impl IntoResponse for ValidationError {
    fn into_response(self) -> Response {
        match self {
            ValidationError::ExtractionFailed(missing_fields) => (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({
                    "error": "missing_required_fields",
                    "details": missing_fields
                })),
            )
                .into_response(),
            ValidationError::ValidationFailed(errors) => {
                let error_messages = format_validation_errors(&errors);
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    axum::Json(serde_json::json!({
                        "error": "validation_failed",
                        "details": error_messages
                    })),
                )
                    .into_response()
            }
        }
    }
}

fn format_validation_errors(errors: &ValidationErrors) -> Vec<String> {
    errors
        .field_errors()
        .iter()
        .flat_map(|(field, errors)| {
            errors.iter().map(move |error| {
                if let Some(message) = &error.message {
                    format!("Field '{}': {}", field, message)
                } else {
                    match error.code.as_ref() {
                        "required" => format!("Field '{}' is required", field),
                        "email" => format!("Field '{}' must be a valid email", field),
                        "length" => format!("Field '{}' has invalid length", field),
                        _ => format!("Field '{}' is invalid", field),
                    }
                }
            })
        })
        .collect()
}
