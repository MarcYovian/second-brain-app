use laravel::console::{Console, command};

use crate::actions::vault_sync as vault_sync_action;
use crate::models::AutomationTrigger;

use super::run_for_vaults;

/// Synchronize the vault git repository and record the automation run.
#[command("vault:sync")]
pub async fn vault_sync(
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
            let run = vault_sync_action::run(&ctx, trigger).await?;
            Ok(vec![format!("[{}] {}", ctx.slug(), run.summary)])
        },
    )
    .await?;

    if status == 0 {
        console.success("Vault sync completed.");
    }

    Ok(status)
}
