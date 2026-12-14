use laravel::config::Section;
use laravel::prelude::*;
use serde_json::json;

use crate::config::VaultConfig;
use crate::vault::{VaultContext, hybrid_search};

const DEFAULT_LIMIT: usize = 15;
const MAX_LIMIT: usize = 50;

#[laravel::query]
#[derive(Debug, Clone, Default)]
pub struct SearchQueryParams {
    pub q: Option<String>,
    pub mode: Option<String>,
    pub limit: Option<usize>,
}

pub async fn index(
    vault_config: Section<VaultConfig>,
    Query(params): Query<SearchQueryParams>,
) -> laravel::Result<Json<serde_json::Value>> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    let query_str = params.q.unwrap_or_default().trim().to_string();
    let limit = params.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let (mode_label, alpha) = match params
        .mode
        .as_deref()
        .map(str::trim)
        .unwrap_or("hybrid")
        .to_ascii_lowercase()
        .as_str()
    {
        "text" => ("text", 0.0),
        "semantic" => ("semantic", 1.0),
        _ => ("hybrid", 0.5),
    };

    let results = hybrid_search(&ctx, &query_str, limit, alpha, None).await?;

    Ok(Json(json!({
        "query": query_str,
        "mode": mode_label,
        "results": results,
    })))
}
