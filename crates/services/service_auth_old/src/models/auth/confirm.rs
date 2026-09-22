use lib_web::protocol::PermMask;
use serde::Deserialize;

/// Used for building Confirmation page
#[derive(Deserialize, Debug)]
pub struct ConfirmParams {
    pub packed: String,
}

impl validator::Validate for ConfirmParams {
    fn validate(&self) -> Result<(), validator::ValidationErrors> {
        let mut errors = validator::ValidationErrors::new();

        if self.packed.is_empty() {
            let mut err = validator::ValidationError::new("required");
            err.message = Some("packed state is required".into());
            errors.add("packed", err);
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Used for handling POST from Confirmation page
#[derive(Deserialize, Debug)]
pub struct ConfirmRequest {
    pub packed: String,           // packed state
    pub confirmed: bool,          // подтвердил ли пользователь
    pub approved_perms: PermMask, // какие права выбрал
}

impl validator::Validate for ConfirmRequest {
    fn validate(&self) -> std::result::Result<(), validator::ValidationErrors> {
        let mut errors = validator::ValidationErrors::new();

        if self.packed.is_empty() {
            let mut err = validator::ValidationError::new("required");
            err.message = Some("packed state is required".into());
            errors.add("packed", err);
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}
