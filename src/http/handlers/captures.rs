use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::capture_text;
use crate::config::VaultConfig;
use crate::vault::Vault;

#[laravel::input]
#[validate(anyone)]
pub struct CaptureInput {
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(required)]
    pub text: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

pub async fn store(
    vault_config: Section<VaultConfig>,
    Valid(input): Valid<CaptureInput>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let vault = Vault::new(&vault_config.path)?;
    let result = capture_text(&vault, &input.title, &input.text, &input.tags).await?;

    Ok((StatusCode::CREATED, Json(json!({ "data": result }))))
}
