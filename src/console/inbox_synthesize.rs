use laravel::console::{Console, command};

use crate::actions::inbox_synthesis;
use crate::config::VaultConfig;
use crate::models::AutomationTrigger;
use crate::vault::Vault;

/// Synthesize pending notes from `00_raw/inbox/` into `02_wiki/`.
#[command("inbox:synthesize")]
pub async fn inbox_synthesize(
    /// Mark this run as manually triggered.
    #[arg(long)]
    manual: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let vault_path = laravel::config().section::<VaultConfig>().path.clone();
    let vault = Vault::new(&vault_path)?;
    let trigger = AutomationTrigger::from_manual_flag(manual);
    let run = inbox_synthesis::run(&vault, trigger).await?;

    console.line(&run.summary);
    console.success("Inbox synthesis completed.");

    Ok(())
}
