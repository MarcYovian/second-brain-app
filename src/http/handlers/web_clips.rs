use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::capture_web_clip;
use crate::config::VaultConfig;
use crate::vault::VaultContext;

#[laravel::input]
#[validate(anyone)]
pub struct WebClipInput {
    #[validate(required, url, max_length(2048))]
    pub url: String,
    pub title: Option<String>,
    #[validate(required)]
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

pub async fn store(
    vault_config: Section<VaultConfig>,
    Valid(input): Valid<WebClipInput>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    let result = capture_web_clip(&ctx, &input.url, input.title.as_deref(), &input.content, &input.tags).await?;

    Ok((StatusCode::CREATED, Json(json!({ "data": result }))))
}
