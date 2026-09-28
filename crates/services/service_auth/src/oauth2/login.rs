use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct LoginParams {
    pub packed: String,
    pub username: Option<String>,
}
