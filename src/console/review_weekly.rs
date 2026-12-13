use laravel::console::{Console, command};

use crate::actions::weekly_review;
use crate::config::VaultConfig;
use crate::models::AutomationTrigger;
use crate::vault::Vault;

/// Generate or update the weekly periodic review note.
#[command("review:weekly")]
pub async fn review_weekly(
    /// Mark this run as manually triggered.
    #[arg(long)]
    manual: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let vault_path = laravel::config().section::<VaultConfig>().path.clone();
    let vault = Vault::new(&vault_path)?;
    let trigger = AutomationTrigger::from_manual_flag(manual);
    let run = weekly_review::run(&vault, trigger).await?;

    console.line(&run.summary);
    console.success("Weekly review completed.");

    Ok(())
}
