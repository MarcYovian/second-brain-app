use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::daily_harvest::{self, HarvestInput, HarvestItem};
use crate::config::VaultConfig;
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

pub async fn store(
    vault_config: Section<VaultConfig>,
    Valid(input): Valid<DailyHarvestRequest>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    if let Some(ref raw_date) = input.date {
        let trimmed = raw_date.trim();
        if !trimmed.is_empty() && trimmed.parse::<Date>().is_err() {
            invalid!(date => format!("Invalid harvest date `{trimmed}`: expected YYYY-MM-DD."));
        }
    }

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

    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    let result = daily_harvest::run(&ctx, harvest_input).await?;

    Ok((StatusCode::CREATED, Json(json!({ "data": result }))))
}
