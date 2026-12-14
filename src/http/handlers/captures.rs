use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::capture_text;
use crate::config::VaultConfig;
use crate::vault::VaultContext;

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
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    let result = capture_text(&ctx, &input.title, &input.text, &input.tags).await?;

    Ok((StatusCode::CREATED, Json(json!({ "data": result }))))
}
