use laravel::console::{Console, command};

use crate::actions::weekly_review;
use crate::models::AutomationTrigger;

use super::run_for_vaults;

/// Generate or update the weekly periodic review note.
#[command("review:weekly")]
pub async fn review_weekly(
    /// Mark this run as manually triggered.
    #[arg(long)]
    manual: bool,
    /// Target a single active vault by slug (defaults to all active vaults).
    #[arg(long)]
    vault: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let trigger = AutomationTrigger::from_manual_flag(manual);
    let status = run_for_vaults(
        vault.as_deref(),
        false,
        "No active vaults configured.",
        console,
        |ctx| async move {
            let run = weekly_review::run(&ctx, trigger).await?;
            Ok(vec![format!("[{}] {}", ctx.slug(), run.summary)])
        },
    )
    .await?;

    if status == 0 {
        console.success("Weekly review completed.");
    }

    Ok(status)
}
