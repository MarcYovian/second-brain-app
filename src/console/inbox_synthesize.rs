use laravel::console::{Console, command};

use crate::actions::inbox_synthesis;
use crate::models::AutomationTrigger;

use super::run_for_vaults;

/// Synthesize pending notes from `00_raw/inbox/` into `02_wiki/`.
#[command("inbox:synthesize")]
pub async fn inbox_synthesize(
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
            let run = inbox_synthesis::run(&ctx, trigger).await?;
            Ok(vec![format!("[{}] {}", ctx.slug(), run.summary)])
        },
    )
    .await?;

    if status == 0 {
        console.success("Inbox synthesis completed.");
    }

    Ok(status)
}
