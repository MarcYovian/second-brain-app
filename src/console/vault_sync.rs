use laravel::console::{Console, command};

use crate::actions::vault_sync as vault_sync_action;
use crate::config::VaultConfig;
use crate::models::AutomationTrigger;

/// Synchronize the vault git repository and record the automation run.
#[command("vault:sync")]
pub async fn vault_sync(
    /// Mark this run as manually triggered.
    #[arg(long)]
    manual: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let vault_config = laravel::config().section::<VaultConfig>().clone();
    let trigger = AutomationTrigger::from_manual_flag(manual);
    let run = vault_sync_action::run_from_config(&vault_config, trigger).await?;

    console.line(&run.summary);
    console.success("Vault sync completed.");

    Ok(())
}
