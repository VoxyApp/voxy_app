use crate::oauth2::validate;
use serde::{Deserialize, Serialize};

/// Used for handling POST from Register page
#[derive(Deserialize, Serialize, Debug)]
pub struct RegisterForm {
    pub packed: String,

    pub username: String,

    pub password: String,
}

impl validator::Validate for RegisterForm {
    fn validate(&self) -> Result<(), validator::ValidationErrors> {
        let mut errors = validator::ValidationErrors::new();

        validate::username(&mut errors, &self.username);
        validate::password(&mut errors, &self.password, true);

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}
