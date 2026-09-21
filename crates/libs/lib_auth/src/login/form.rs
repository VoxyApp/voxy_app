use crate::oauth2::validate;
use serde::{Deserialize, Serialize};

/// Used for handling POST from Login page
#[derive(Deserialize, Serialize, Debug)]
pub struct LoginForm {
    pub packed: String,

    pub username: String,

    pub password: String,
}

impl validator::Validate for LoginForm {
    fn validate(&self) -> Result<(), validator::ValidationErrors> {
        let mut errors = validator::ValidationErrors::new();

        validate::username(&mut errors, &self.username);

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}
