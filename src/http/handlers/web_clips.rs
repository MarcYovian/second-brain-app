use laravel::axum::Extension;
use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::capture_web_clip;
use crate::config::VaultConfig;
use crate::http::middleware::resolve_single_grant_or_400;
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

pub async fn store_vault(
    Extension(ctx): Extension<VaultContext>,
    Valid(input): Valid<WebClipInput>,
) -> laravel::Result<Response> {
    execute_web_clip(&ctx, input).await
}

pub async fn store(vault_config: Section<VaultConfig>, Valid(input): Valid<WebClipInput>) -> laravel::Result<Response> {
    let ctx = match resolve_single_grant_or_400(&vault_config).await {
        Ok(ctx) => ctx,
        Err(resp) => return Ok(resp),
    };

    if !ctx.has_ability("capture") {
        return Ok((
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Token lacks required ability: capture" })),
        )
            .into_response());
    }

    execute_web_clip(&ctx, input).await
}

async fn execute_web_clip(ctx: &VaultContext, input: WebClipInput) -> laravel::Result<Response> {
    let result = capture_web_clip(ctx, &input.url, input.title.as_deref(), &input.content, &input.tags).await?;

    Ok((StatusCode::CREATED, Json(json!({ "data": result }))).into_response())
}
