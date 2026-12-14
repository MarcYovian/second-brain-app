use laravel::axum::Extension;
use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::daily_harvest::{self, HarvestInput, HarvestItem};
use crate::config::VaultConfig;
use crate::http::middleware::resolve_single_grant_or_400;
use crate::vault::VaultContext;

#[laravel::input]
#[validate(anyone)]
pub struct DailyHarvestRequest {
    pub date: Option<String>,
    #[validate(required, min_items(1), max_items(500))]
    pub items: Vec<DailyHarvestItemRequest>,
}

#[laravel::input]
pub struct DailyHarvestItemRequest {
    #[validate(required, max_length(100))]
    pub source: String,
    #[validate(required, max_length(2000))]
    pub text: String,
    #[serde(default, alias = "ref")]
    #[validate(max_length(500))]
    pub reference: Option<String>,
}

pub async fn store_vault(
    Extension(ctx): Extension<VaultContext>,
    Valid(input): Valid<DailyHarvestRequest>,
) -> laravel::Result<Response> {
    execute_daily_harvest(&ctx, input).await
}

pub async fn store(
    vault_config: Section<VaultConfig>,
    Valid(input): Valid<DailyHarvestRequest>,
) -> laravel::Result<Response> {
    validate_harvest_date(&input)?;

    let ctx = match resolve_single_grant_or_400(&vault_config).await {
        Ok(ctx) => ctx,
        Err(resp) => return Ok(resp),
    };

    if !ctx.has_ability("harvest") {
        return Ok((
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Token lacks required ability: harvest" })),
        )
            .into_response());
    }

    execute_daily_harvest(&ctx, input).await
}

fn validate_harvest_date(input: &DailyHarvestRequest) -> laravel::Result<()> {
    if let Some(ref raw_date) = input.date {
        let trimmed = raw_date.trim();
        if !trimmed.is_empty() && trimmed.parse::<Date>().is_err() {
            invalid!(date => format!("Invalid harvest date `{trimmed}`: expected YYYY-MM-DD."));
        }
    }
    Ok(())
}

async fn execute_daily_harvest(ctx: &VaultContext, input: DailyHarvestRequest) -> laravel::Result<Response> {
    validate_harvest_date(&input)?;

    let harvest_input = HarvestInput {
        date: input.date,
        items: input
            .items
            .into_iter()
            .map(|item| HarvestItem {
                source: item.source,
                text: item.text,
                reference: item.reference,
            })
            .collect(),
    };

    let result = daily_harvest::run(ctx, harvest_input).await?;

    Ok((StatusCode::CREATED, Json(json!({ "data": result }))).into_response())
}
