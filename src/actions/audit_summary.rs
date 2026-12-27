use std::collections::HashMap;
use std::time::Duration;

use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{ApiToken, McpAuditLog};
use crate::vault::{VaultContext, scope};

pub const DEFAULT_AUDIT_WINDOW_DAYS: i64 = 30;
const TOP_TOOLS_LIMIT: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolUsageRow {
    pub tool: String,
    pub total: usize,
    pub errors: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TokenActivityRow {
    pub api_token_id: Option<i64>,
    pub token_name: String,
    pub total: usize,
    pub errors: usize,
    pub last_called_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct McpAuditSummary {
    pub window_days: i64,
    pub total_calls: usize,
    pub error_count: usize,
    pub error_rate: f64,
    pub top_tools: Vec<ToolUsageRow>,
    pub token_activity: Vec<TokenActivityRow>,
}

/// Aggregate vault-scoped MCP tool invocation metrics over the trailing `window_days`.
pub async fn summarize(ctx: &VaultContext, window_days: i64) -> laravel::Result<McpAuditSummary> {
    let window_days = window_days.clamp(1, 365);
    let cutoff = laravel::now().timestamp() - Duration::from_secs(window_days as u64 * 86_400);

    let rows = scope::audit_logs(ctx)
        .filter(McpAuditLog::created_at.ge(cutoff))
        .order_by(McpAuditLog::created_at.desc())
        .get()
        .await?;

    let total_calls = rows.len();
    let mut error_count = 0usize;
    let mut by_tool: HashMap<String, (usize, usize)> = HashMap::new();
    let mut by_token: HashMap<Option<i64>, (usize, usize, Timestamp)> = HashMap::new();

    for row in rows {
        let is_err = !row.ok;
        if is_err {
            error_count += 1;
        }

        let tool_entry = by_tool.entry(row.tool).or_insert((0, 0));
        tool_entry.0 += 1;
        if is_err {
            tool_entry.1 += 1;
        }

        let token_entry = by_token.entry(row.api_token_id).or_insert((0, 0, row.created_at));
        token_entry.0 += 1;
        if is_err {
            token_entry.1 += 1;
        }
        if row.created_at > token_entry.2 {
            token_entry.2 = row.created_at;
        }
    }

    let token_ids: Vec<i64> = by_token.keys().copied().flatten().collect();
    let token_names: HashMap<i64, String> = if token_ids.is_empty() {
        HashMap::new()
    } else {
        ApiToken::query()
            .filter(ApiToken::id.is_in(token_ids))
            .get()
            .await?
            .into_iter()
            .map(|token| (token.id, token.name))
            .collect()
    };

    let mut top_tools: Vec<ToolUsageRow> = by_tool
        .into_iter()
        .map(|(tool, (total, errors))| ToolUsageRow { tool, total, errors })
        .collect();
    top_tools.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.tool.cmp(&b.tool)));
    top_tools.truncate(TOP_TOOLS_LIMIT);

    let mut token_activity: Vec<TokenActivityRow> = by_token
        .into_iter()
        .map(|(api_token_id, (total, errors, last_called_at))| {
            let token_name = match api_token_id {
                Some(id) => token_names
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| format!("Deleted Token #{id}")),
                None => "OAuth / Session".to_string(),
            };
            TokenActivityRow {
                api_token_id,
                token_name,
                total,
                errors,
                last_called_at,
            }
        })
        .collect();
    token_activity.sort_by(|a, b| {
        b.last_called_at
            .cmp(&a.last_called_at)
            .then_with(|| b.total.cmp(&a.total))
    });

    let error_rate = if total_calls == 0 {
        0.0
    } else {
        ((error_count as f64 / total_calls as f64) * 1000.0).round() / 10.0
    };

    Ok(McpAuditSummary {
        window_days,
        total_calls,
        error_count,
        error_rate,
        top_tools,
        token_activity,
    })
}

/// Permanently delete `mcp_audit_logs` records older than `retention_days` across all vaults.
pub async fn prune_audit_logs(retention_days: i64) -> laravel::Result<u64> {
    let days = retention_days.max(1) as u64;
    let cutoff = laravel::now().timestamp() - Duration::from_secs(days * 86_400);
    let deleted = McpAuditLog::query()
        .filter(McpAuditLog::created_at.lt(cutoff))
        .delete()
        .await?;
    Ok(deleted)
}
