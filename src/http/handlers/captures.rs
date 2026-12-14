use laravel::axum::Extension;
use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::capture_text;
use crate::config::VaultConfig;
use crate::http::middleware::resolve_single_grant_or_400;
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

pub async fn store_vault(
    Extension(ctx): Extension<VaultContext>,
    Valid(input): Valid<CaptureInput>,
) -> laravel::Result<Response> {
    execute_capture(&ctx, input).await
}

pub async fn store(vault_config: Section<VaultConfig>, Valid(input): Valid<CaptureInput>) -> laravel::Result<Response> {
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

    execute_capture(&ctx, input).await
}

async fn execute_capture(ctx: &VaultContext, input: CaptureInput) -> laravel::Result<Response> {
    let result = capture_text(ctx, &input.title, &input.text, &input.tags).await?;

    Ok((StatusCode::CREATED, Json(json!({ "data": result }))).into_response())
}
