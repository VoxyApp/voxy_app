use lib_web::oauth2::validate;
use serde::Deserialize;

/// Used for building Login page - только packed!
#[derive(Debug, Deserialize)]
pub struct LoginParams {
    pub packed: String,
    pub username: Option<String>,
}

impl validator::Validate for LoginParams {
    fn validate(&self) -> Result<(), validator::ValidationErrors> {
        let mut errors = validator::ValidationErrors::new();

        if self.packed.is_empty() {
            let mut err = validator::ValidationError::new("required");
            err.message = Some("packed state is required".into());
            errors.add("packed", err);
        }

        if let Some(username) = &self.username {
            validate::username(&mut errors, username);
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Login form POST
#[derive(Debug, Deserialize)]
pub struct LoginForm {
    pub packed: String,
    pub username: String,
    pub password: String,
}

impl validator::Validate for LoginForm {
    fn validate(&self) -> Result<(), validator::ValidationErrors> {
        let mut errors = validator::ValidationErrors::new();

        if self.packed.is_empty() {
            let mut err = validator::ValidationError::new("required");
            err.message = Some("packed state is required".into());
            errors.add("packed", err);
        }

        validate::username(&mut errors, &self.username);

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}
