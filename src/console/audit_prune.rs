use laravel::console::{Console, command};

use crate::actions::audit_summary::{DEFAULT_AUDIT_WINDOW_DAYS, prune_audit_logs};

/// Delete MCP audit log records older than the configured retention window (default 30 days).
#[command("audit:prune")]
pub async fn audit_prune(
    /// Retention window in days (minimum 1, default 30).
    #[arg(long, default_value_t = DEFAULT_AUDIT_WINDOW_DAYS)]
    days: i64,
    console: &mut Console,
) -> laravel::Result<u8> {
    let effective_days = days.max(1);
    let deleted = prune_audit_logs(effective_days).await?;
    console.success(format!(
        "Pruned {deleted} MCP audit log record(s) older than {effective_days} day(s)."
    ));
    Ok(0)
}
